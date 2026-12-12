//! Real Horizon 26.3 GPU 3D ESP, Throttled Block Scanner, Trails, Waypoints,
//! 2D HUD suite, and Camera/Fog/FOV render hooks for DYTON PRO+ v2.1.
//!
//! Zero external crates (`std` + `mod_api` only). Every GPU batch respects
//! `WorldDrawContext::usage()` capacities and validates finite coordinates so
//! `lines()` / `quads()` never reject a frame with `DrawError`.

use crate::font::{self, StyledDrawExt};
use crate::gui_primitives::{
    draw_prism_chromatic_border, draw_prism_liquid_panel, draw_rounded_rect,
    draw_rounded_rect_gradient, prism_secondary_accent,
};
use crate::math::{aabb_corners, facing_direction, ndc_to_screen, Vec3d, BOX_EDGES, BOX_FACES};
use crate::state::{DytonState, EspBlockEntry, TargetSnapshot, ThemePalette};
#[allow(unused_imports)]
use mod_api::prelude::*;
use mod_api::{
    BlockKey, CameraDistanceEvent, CameraSubmersionEvent, ClientHost, ComputeFogColorEvent,
    ComputeFovEvent, CrosshairTarget, DrawContext, EntityRef, EquipmentSlot, FogType,
    GuiRenderPostEvent, LevelRef, RenderFogEvent, RenderLevelStage, RenderLevelStageEvent,
    WorldDepth, WorldLine, WorldQuad,
};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Block probes executed per client tick in the progressive rolling scanner (tuned for dual-core laptops).
const PROBES_PER_TICK: usize = 1280;
/// Maximum cached ESP blocks kept for 3D rendering (sorted closest-first).
const MAX_CACHED_ESP_BLOCKS: usize = 512;
/// Maximum cached entries re-verified per tick so broken chests/mined ores disappear quickly.
const REVERIFY_PER_TICK: usize = 12;

/// Persistent rolling state for progressive outward-shell block scanning (reaches 48-64 blocks
/// cleanly across ticks without stalling FPS or getting stuck at 5 blocks).
#[derive(Default)]
struct BlockScanRuntime {
    origin: [i32; 3],
    radius_xz: i32,
    radius_y: i32,
    flags_mask: u16,
    cur_shell: i32,
    cur_idx: usize,
    reverify_cursor: usize,
    entries: HashMap<[i32; 3], EspBlockEntry>,
    idle_cooldown_ticks: u32,
    dirty: bool,
}

static BLOCK_SCAN_RT: OnceLock<Mutex<BlockScanRuntime>> = OnceLock::new();

fn block_scan_rt() -> &'static Mutex<BlockScanRuntime> {
    BLOCK_SCAN_RT.get_or_init(|| Mutex::new(BlockScanRuntime::default()))
}

/// Exact number of unique surface coordinates on hollow Chebyshev shell `shell >= 1`
/// clamped vertically to `[-ry..=ry]`.
#[inline]
fn shell_point_count(shell: i32, ry: i32) -> usize {
    if shell <= 0 || ry < 0 {
        return 0;
    }
    let s = shell as usize;
    let side = 2 * s + 1;
    let (caps, wall_y_count) = if shell <= ry {
        (2 * side * side, 2 * s - 1)
    } else {
        (0, (2 * ry + 1) as usize)
    };
    caps + wall_y_count * (8 * s)
}

/// O(1) bijective mapping from `idx in 0..shell_point_count(shell, ry)` to `(dx, dy, dz)`
/// on hollow Chebyshev shell `shell >= 1` with `|dy| <= ry`. Zero wasted interior iterations!
#[inline]
fn shell_point_at(shell: i32, ry: i32, mut idx: usize) -> [i32; 3] {
    let s = shell as usize;
    let side = 2 * s + 1;
    let (y_min, caps) = if shell <= ry {
        let cap_area = side * side;
        if idx < cap_area {
            let dx = -shell + (idx / side) as i32;
            let dz = -shell + (idx % side) as i32;
            return [dx, shell, dz];
        }
        idx -= cap_area;
        if idx < cap_area {
            let dx = -shell + (idx / side) as i32;
            let dz = -shell + (idx % side) as i32;
            return [dx, -shell, dz];
        }
        idx -= cap_area;
        (-(shell - 1), 2 * cap_area)
    } else {
        (-ry, 0)
    };
    let _ = caps;
    let perim = 8 * s;
    let layer = idx / perim;
    let rem = idx % perim;
    let dy = y_min + layer as i32;
    if rem < side {
        [-shell + rem as i32, dy, -shell]
    } else if rem < 2 * side {
        [-shell + (rem - side) as i32, dy, shell]
    } else {
        let side_inner = side - 2;
        let r2 = rem - 2 * side;
        if r2 < side_inner {
            [-shell, dy, -shell + 1 + r2 as i32]
        } else {
            [shell, dy, -shell + 1 + (r2 - side_inner) as i32]
        }
    }
}

/// Live screen rectangles of active HUD widgets recorded each frame for the interactive `hud_editor`.
static HUD_WIDGET_RECTS: OnceLock<Mutex<Vec<(&'static str, &'static str, [f32; 4])>>> =
    OnceLock::new();

fn hud_rects_store() -> &'static Mutex<Vec<(&'static str, &'static str, [f32; 4])>> {
    HUD_WIDGET_RECTS.get_or_init(|| Mutex::new(Vec::with_capacity(12)))
}

/// Returns the latest `(widget_id, display_name, [x, y, w, h])` list for interactive HUD dragging.
pub fn snapshot_hud_widget_rects() -> Vec<(&'static str, &'static str, [f32; 4])> {
    hud_rects_store()
        .lock()
        .map(|v| v.clone())
        .unwrap_or_default()
}

#[inline]
fn record_hud_rect(id: &'static str, label: &'static str, rect: [f32; 4]) {
    if let Ok(mut store) = hud_rects_store().lock() {
        store.push((id, label, rect));
    }
}

#[inline]
fn hud_offset(state: &DytonState, id: &str) -> [f32; 2] {
    state.hud_offsets.get(id).copied().unwrap_or([0.0, 0.0])
}

/// Non-blocking Linux MPRIS (`playerctl`) media snapshot for the Now Playing Prism Liquid Glass card.
#[derive(Debug, Clone, Default)]
struct NowPlayingMedia {
    playing: bool,
    title: String,
    artist: String,
    progress: f32,
}

static NOW_PLAYING_STATE: OnceLock<Mutex<NowPlayingMedia>> = OnceLock::new();
#[cfg(not(test))]
static NOW_PLAYING_SPAWNED: OnceLock<()> = OnceLock::new();

fn read_now_playing_nonblocking() -> Option<NowPlayingMedia> {
    #[cfg(not(test))]
    NOW_PLAYING_SPAWNED.get_or_init(|| {
        let store = NOW_PLAYING_STATE.get_or_init(|| Mutex::new(NowPlayingMedia::default()));
        let _ = std::thread::Builder::new()
            .name("dyton-mpris".to_string())
            .spawn(move || loop {
                let mut next = NowPlayingMedia::default();
                if let Ok(out) = std::process::Command::new("playerctl")
                    .args([
                        "metadata",
                        "--format",
                        "{{status}}|||{{title}}|||{{artist}}|||{{position}}|||{{mpris:length}}",
                    ])
                    .output()
                {
                    if out.status.success() {
                        let txt = String::from_utf8_lossy(&out.stdout);
                        let parts: Vec<&str> = txt.trim().split("|||").collect();
                        if parts.len() >= 3 && !parts[1].trim().is_empty() {
                            next.playing = parts[0].eq_ignore_ascii_case("Playing");
                            next.title = parts[1].trim().to_string();
                            next.artist = parts[2].trim().to_string();
                            let pos_us = parts.get(3).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                            let len_us = parts.get(4).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                            next.progress = if len_us > 1000.0 {
                                (pos_us / len_us).clamp(0.0, 1.0) as f32
                            } else {
                                0.0
                            };
                        }
                    }
                }
                if let Ok(mut guard) = store.lock() {
                    *guard = next;
                }
                std::thread::sleep(std::time::Duration::from_millis(2000));
            });
    });

    let guard = NOW_PLAYING_STATE
        .get_or_init(|| Mutex::new(NowPlayingMedia::default()))
        .lock()
        .ok()?;
    if guard.title.is_empty() {
        None
    } else {
        Some(guard.clone())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CachedBlockKind {
    Ignore,
    OreValuable(u32),
    OreCommon(u32),
    Chest(u32),
    Portal(u32),
    Structure(u32),
    Block(u32),
}

static BLOCK_KEY_CACHE: OnceLock<Mutex<HashMap<BlockKey, CachedBlockKind>>> = OnceLock::new();

fn block_key_cache() -> &'static Mutex<HashMap<BlockKey, CachedBlockKind>> {
    BLOCK_KEY_CACHE.get_or_init(|| Mutex::new(HashMap::with_capacity(256)))
}

fn classify_block_id_once(block_id: &str) -> CachedBlockKind {
    if block_id.is_empty()
        || block_id == "minecraft:air"
        || block_id == "minecraft:cave_air"
        || block_id == "minecraft:void_air"
        || block_id == "minecraft:stone"
        || block_id == "minecraft:deepslate"
        || block_id == "minecraft:dirt"
        || block_id == "minecraft:grass_block"
        || block_id == "minecraft:netherrack"
        || block_id == "minecraft:water"
    {
        return CachedBlockKind::Ignore;
    }
    if block_id.contains("diamond_ore") {
        return CachedBlockKind::OreValuable(0xFF00_F5D4);
    }
    if block_id.contains("emerald_ore") {
        return CachedBlockKind::OreValuable(0xFF10_B981);
    }
    if block_id.contains("ancient_debris") {
        return CachedBlockKind::OreValuable(0xFFFF_3B5C);
    }
    if block_id.contains("gold_ore") {
        return CachedBlockKind::OreValuable(0xFFF5_9E0B);
    }
    if block_id.contains("redstone_ore") {
        return CachedBlockKind::OreValuable(0xFFEF_4444);
    }
    if block_id.contains("lapis_ore") {
        return CachedBlockKind::OreValuable(0xFF3B_82F6);
    }
    if block_id.contains("iron_ore") {
        return CachedBlockKind::OreValuable(0xFFE2_E8F0);
    }
    if block_id.contains("_ore") || block_id.contains("amethyst_cluster") {
        return CachedBlockKind::OreCommon(0xFF94_A3B8);
    }
    if block_id.contains("ender_chest") {
        return CachedBlockKind::Chest(0xFFA8_55F7);
    }
    if block_id.contains("shulker_box") {
        return CachedBlockKind::Chest(0xFFFF_007F);
    }
    if block_id.contains("chest") || block_id.contains("barrel") {
        return CachedBlockKind::Chest(0xFFF5_9E0B);
    }
    if block_id.contains("end_portal")
        || block_id.contains("nether_portal")
        || block_id.contains("end_gateway")
    {
        return CachedBlockKind::Portal(0xFF9B_5DE5);
    }
    if block_id.contains("spawner")
        || block_id.contains("vault")
        || block_id.contains("beacon")
        || block_id.contains("conduit")
        || block_id.contains("enchanting_table")
        || block_id.contains("lodestone")
        || block_id.contains("dragon_egg")
    {
        return CachedBlockKind::Structure(0xFFEC_4899);
    }
    if block_id.contains("obsidian")
        || block_id.contains("respawn_anchor")
        || block_id.contains("tnt")
        || block_id.contains("anvil")
        || block_id.contains("brewing_stand")
        || block_id.contains("hopper")
        || block_id.contains("_bed")
    {
        return CachedBlockKind::Block(0xFF38_BDF8);
    }
    CachedBlockKind::Ignore
}

fn match_cached_block_kind(
    kind: CachedBlockKind,
    pos: [i32; 3],
    flags: &BlockScanFlags,
) -> Option<EspBlockEntry> {
    match kind {
        CachedBlockKind::Ignore => None,
        CachedBlockKind::OreValuable(color) if flags.ore_esp || flags.xray => Some(EspBlockEntry {
            pos,
            color,
            filled: (flags.ore_esp && flags.ore_filled) || (flags.xray && flags.xray_filled),
            category: if flags.xray { "xray" } else { "ore" },
        }),
        CachedBlockKind::OreCommon(color) if flags.ore_esp => Some(EspBlockEntry {
            pos,
            color,
            filled: flags.ore_filled,
            category: "ore",
        }),
        CachedBlockKind::Chest(color) if flags.chest_esp => Some(EspBlockEntry {
            pos,
            color,
            filled: flags.chest_filled,
            category: "chest",
        }),
        CachedBlockKind::Portal(color) if flags.portal_esp => Some(EspBlockEntry {
            pos,
            color,
            filled: flags.portal_filled,
            category: "portal",
        }),
        CachedBlockKind::Structure(color) if flags.structure_esp => Some(EspBlockEntry {
            pos,
            color,
            filled: flags.structure_filled,
            category: "structure",
        }),
        CachedBlockKind::Block(color) if flags.block_esp => Some(EspBlockEntry {
            pos,
            color,
            filled: flags.block_filled,
            category: "block",
        }),
        _ => None,
    }
}
/// Notification display lifetime in milliseconds.
const NOTIFICATION_TTL_MS: u64 = 3800;
/// Duration to keep showing the last combat/crosshair target card after losing lock.
const TARGET_HUD_HOLD_MS: u64 = 3000;

/// Coarse entity classification used for color-coding ESP, Chams, Radar, and Nametags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityKindGroup {
    Friend,
    Player,
    Hostile,
    Passive,
    Other,
}

impl EntityKindGroup {
    #[inline]
    pub const fn default_color(self) -> u32 {
        match self {
            Self::Friend => 0xFF38_BDF8,  // Sky blue
            Self::Player => 0xFF00_F5D4,  // Neon cyan
            Self::Hostile => 0xFFFF_3B5C, // Crimson
            Self::Passive => 0xFF10_B981, // Emerald
            Self::Other => 0xFFF5_9E0B,   // Amber
        }
    }
}

/// Tick-rate visual state updater called from `Hooks::client_tick_pre`.
///
/// Updates:
/// - Player 3D movement trail ring buffer (`trails`)
/// - Throttled outward-shell block scanner (`ore_esp`, `chest_esp`, `end_portal_esp`,
///   `xray`, `block_esp`, `structure_esp`)
pub fn on_client_tick(host: &dyn ClientHost, state: &mut DytonState) {
    if !host.playing() {
        return;
    }

    let Some(lp) = host.local_player() else {
        return;
    };
    let player_ent = lp.entity();
    let player_pos = player_ent
        .position(host)
        .or_else(|| host.camera().map(|c| c.position));

    // 1. Trails breadcrumb ring buffer
    if state.is_enabled("trails") {
        if let Some(pos) = player_pos {
            if is_finite_vec3(pos) {
                // Slightly above feet so the ribbon floats visibly above ground blocks
                state.push_trail_point([pos[0], pos[1] + 0.12, pos[2]]);
            }
        }
    } else if !state.trail_points.is_empty() {
        state.trail_points.clear();
    }

    // 2. Progressive time-sliced outward-shell block scanner (reaches 48-64 blocks smoothly!)
    let scan_flags = BlockScanFlags::from_state(state);
    if !scan_flags.any_enabled() {
        if !state.cached_esp_blocks.is_empty() {
            state.cached_esp_blocks.clear();
        }
        if let Ok(mut rt) = block_scan_rt().lock() {
            if !rt.entries.is_empty() || rt.cur_shell != 0 {
                rt.entries.clear();
                rt.cur_shell = 0;
                rt.cur_idx = 0;
                rt.flags_mask = 0;
            }
        }
        return;
    }

    let Some(pos) = player_pos else { return };
    let Some(level) = lp.level(host) else { return };
    if !is_finite_vec3(pos) {
        return;
    }

    let ox = pos[0].floor() as i32;
    let oy = pos[1].floor() as i32;
    let oz = pos[2].floor() as i32;
    let rx = scan_flags.max_radius.clamp(8, 64);
    let ry = (rx / 2).clamp(8, 28);
    let mask = scan_flags.flags_mask();

    let Ok(mut rt) = block_scan_rt().lock() else {
        return;
    };

    // Detect significant player movement or setting/toggle changes -> reset sweep origin
    // while PRESERVING still-valid distant cached blocks so chests never flicker or vanish!
    let moved_dist = (ox - rt.origin[0])
        .abs()
        .max((oz - rt.origin[2]).abs())
        .max((oy - rt.origin[1]).abs());
    let flags_changed = rt.flags_mask != mask;
    let radius_changed = rt.radius_xz != rx || rt.radius_y != ry;

    if rt.cur_shell == 0 || flags_changed || radius_changed || moved_dist >= 8 {
        rt.origin = [ox, oy, oz];
        rt.radius_xz = rx;
        rt.radius_y = ry;
        rt.flags_mask = mask;
        rt.cur_shell = 1;
        rt.cur_idx = 0;
        rt.idle_cooldown_ticks = 0;

        if flags_changed {
            // Re-filter or clear entries whose category/filled option changed
            rt.entries.clear();
            rt.dirty = true;
        } else {
            let keep_xz = rx + 8;
            let keep_y = ry + 8;
            let before = rt.entries.len();
            rt.entries.retain(|&[bx, by, bz], _| {
                (bx - ox).abs() <= keep_xz
                    && (bz - oz).abs() <= keep_xz
                    && (by - oy).abs() <= keep_y
            });
            if rt.entries.len() != before {
                rt.dirty = true;
            }
        }
    }

    // Lock the BlockKey -> CachedBlockKind cache ONCE for the entire tick (zero per-probe lock overhead!)
    let mut key_cache = match block_key_cache().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };

    let classify_at = |bp: [i32; 3], cache: &mut HashMap<BlockKey, CachedBlockKind>| -> Option<EspBlockEntry> {
        let bk = level.block(host, bp)?;
        let kind = match cache.get(&bk).copied() {
            Some(k) => k,
            None => {
                let id = bk.id(host);
                let k = classify_block_id_once(&id);
                cache.insert(bk, k);
                k
            }
        };
        match_cached_block_kind(kind, bp, &scan_flags)
    };

    // 2a. Incremental re-verification of existing cached blocks (removes broken chests / mined ores!)
    if !rt.entries.is_empty() {
        let keys: Vec<[i32; 3]> = rt.entries.keys().copied().collect();
        let n = keys.len();
        let count = REVERIFY_PER_TICK.min(n);
        let start = rt.reverify_cursor % n;
        for step in 0..count {
            let bp = keys[(start + step) % n];
            if classify_at(bp, &mut key_cache).is_none() {
                rt.entries.remove(&bp);
                rt.dirty = true;
            }
        }
        rt.reverify_cursor = (start + count) % n.max(1);
    }

    // 2b. Advance progressive outward-shell sweep by up to PROBES_PER_TICK blocks (skips while cooling down!)
    if rt.idle_cooldown_ticks > 0 {
        rt.idle_cooldown_ticks -= 1;
    } else {
        let mut probes = 0usize;
        let [sx, sy, sz] = rt.origin;
        while probes < PROBES_PER_TICK && rt.cur_shell <= rt.radius_xz {
            let shell_len = shell_point_count(rt.cur_shell, rt.radius_y);
            if rt.cur_idx >= shell_len {
                rt.cur_shell += 1;
                rt.cur_idx = 0;
                continue;
            }
            let [dx, dy, dz] = shell_point_at(rt.cur_shell, rt.radius_y, rt.cur_idx);
            rt.cur_idx += 1;
            probes += 1;

            let bp = [sx + dx, sy + dy, sz + dz];
            if let Some(entry) = classify_at(bp, &mut key_cache) {
                if rt.entries.insert(bp, entry).is_none() {
                    rt.dirty = true;
                }
            } else if rt.entries.remove(&bp).is_some() {
                rt.dirty = true;
            }
        }

        // Once a full radius sweep finishes, sleep 60 ticks (3s) so stationary players spend 0 probe CPU
        if rt.cur_shell > rt.radius_xz {
            rt.origin = [ox, oy, oz];
            rt.cur_shell = 1;
            rt.cur_idx = 0;
            rt.idle_cooldown_ticks = 60;
        }
    }

    drop(key_cache);

    // Sync sorted closest-first entries into `state.cached_esp_blocks`
    if rt.dirty || state.cached_esp_blocks.len() != rt.entries.len().min(MAX_CACHED_ESP_BLOCKS) {
        let mut sorted: Vec<EspBlockEntry> = rt.entries.values().copied().collect();
        sorted.sort_by_key(|e| {
            let dx = (e.pos[0] - ox) as i64;
            let dy = (e.pos[1] - oy) as i64;
            let dz = (e.pos[2] - oz) as i64;
            dx * dx + dy * dy + dz * dz
        });
        sorted.truncate(MAX_CACHED_ESP_BLOCKS);
        state.cached_esp_blocks = sorted;
        rt.dirty = false;
    }
    state.last_block_scan_tick = state.client_tick_count;
}

/// Real GPU 3D world geometry pass (`Hooks::render_level_stage`).
pub fn handle_render_level_stage(
    host: &dyn ClientHost,
    event: &mut RenderLevelStageEvent<'_>,
    state: &DytonState,
) {
    if event.stage != RenderLevelStage::AfterLevel || !host.playing() || state.konami_stealth {
        return;
    }

    let esp_overlay = state.is_enabled("esp_overlay");
    let player_esp = state.is_enabled("player_esp");
    let chams = state.is_enabled("chams");
    let block_esp_any = !state.cached_esp_blocks.is_empty();
    let block_highlight = state.is_enabled("block_highlight");
    let trails_on = state.is_enabled("trails") && state.trail_points.len() >= 2;
    let waypoints_on = state.is_enabled("waypoints") && !state.waypoints.is_empty();

    let entity_esp_any = esp_overlay || player_esp || chams;
    if !entity_esp_any && !block_esp_any && !block_highlight && !trails_on && !waypoints_on {
        return;
    }

    let usage = event.draw.usage();
    let line_budget = usage.line_capacity.saturating_sub(usage.lines) as usize;
    let quad_budget = usage.quad_capacity.saturating_sub(usage.quads) as usize;
    if line_budget == 0 && quad_budget == 0 {
        return;
    }

    let mut lines: Vec<WorldLine> = Vec::with_capacity(512.min(line_budget));
    let mut quads: Vec<WorldQuad> = Vec::with_capacity(128.min(quad_budget));

    let cam_pos = event.view.camera;
    let cam_opt = host.camera();
    let theme = state.current_theme();

    // 1. Block Highlight (exact looked-at block via crosshair_target / raycast(6.0))
    if block_highlight {
        let target_block = match host.crosshair_target() {
            Some(CrosshairTarget::Block { pos, .. }) => Some([pos.x, pos.y, pos.z]),
            _ => host.raycast(6.0).map(|h| [h.block_x, h.block_y, h.block_z]),
        };
        if let Some([bx, by, bz]) = target_block {
            let eps = 0.004;
            let min = [bx as f64 - eps, by as f64 - eps, bz as f64 - eps];
            let max = [bx as f64 + 1.0 + eps, by as f64 + 1.0 + eps, bz as f64 + 1.0 + eps];
            push_box_lines(
                &mut lines,
                line_budget,
                min,
                max,
                theme.accent,
                2.2,
                WorldDepth::Tested,
            );
            let fill = with_alpha(theme.accent, 0x26);
            push_box_quads(&mut quads, quad_budget, min, max, fill, WorldDepth::Tested);
        }
    }

    // 2. Entity 3D ESP, Player ESP, Tracers, and Chams
    if entity_esp_any {
        if let Some(lp) = host.local_player() {
            let self_id = lp.entity().id();
            if let Some(level) = lp.level(host) {
                let max_dist = if esp_overlay {
                    state.get_float("esp_overlay", "max_distance", 96.0)
                } else {
                    state.get_float("player_esp", "max_distance", 96.0)
                }
                .clamp(16.0, 256.0);
                let max_dist_sq = max_dist * max_dist;

                let draw_tracers = (esp_overlay && state.get_bool("esp_overlay", "tracers", true))
                    || (player_esp && state.get_bool("player_esp", "tracers", true));
                let draw_fill = chams
                    || (esp_overlay && state.get_bool("esp_overlay", "filled", false))
                    || (player_esp && state.get_bool("player_esp", "filled", false));

                let custom_player_color = if player_esp {
                    state.get_color("player_esp", "color", EntityKindGroup::Player.default_color())
                } else {
                    state.get_color("esp_overlay", "color", EntityKindGroup::Player.default_color())
                };

                // Start tracers slightly IN FRONT of the camera along look vector so they never
                // clip behind the near plane.
                let tracer_start = cam_opt.as_ref().map(|cam| {
                    tracer_origin(cam_pos, cam.yaw, cam.pitch)
                }).or_else(|| {
                    lp.entity()
                        .rotation(host)
                        .map(|[yaw, pitch]| tracer_origin(cam_pos, yaw, pitch))
                });

                let entities = query_nearby_entities(host, level, cam_pos, max_dist);
                for ent in entities {
                    if ent.id() == self_id {
                        continue;
                    }
                    let Some([min, max]) = ent.bounding_box(host) else {
                        continue;
                    };
                    if !is_finite_vec3(min) || !is_finite_vec3(max) {
                        continue;
                    }
                    let center = [
                        (min[0] + max[0]) * 0.5,
                        (min[1] + max[1]) * 0.5,
                        (min[2] + max[2]) * 0.5,
                    ];
                    let dist_sq = dist_sq_3d(center, cam_pos);
                    if dist_sq > max_dist_sq {
                        continue;
                    }

                    let group = classify_entity(host, ent, state);
                    // If ONLY `player_esp` is enabled (without `esp_overlay`/`chams`), filter out
                    // non-living clutter and passive animals unless hostile/player/friend.
                    if player_esp && !esp_overlay && !chams {
                        if matches!(group, EntityKindGroup::Other) {
                            continue;
                        }
                    }

                    let color = match group {
                        EntityKindGroup::Player => custom_player_color,
                        _ => group.default_color(),
                    };

                    if esp_overlay || player_esp {
                        let width = match group {
                            EntityKindGroup::Player | EntityKindGroup::Friend => 2.2,
                            EntityKindGroup::Hostile => 2.0,
                            _ => 1.6,
                        };
                        push_box_lines(
                            &mut lines,
                            line_budget,
                            min,
                            max,
                            color,
                            width,
                            WorldDepth::ThroughWalls,
                        );
                    }

                    if draw_fill {
                        let alpha = if chams { 0x42 } else { 0x28 };
                        let fill_color = with_alpha(color, alpha);
                        push_box_quads(
                            &mut quads,
                            quad_budget,
                            min,
                            max,
                            fill_color,
                            WorldDepth::ThroughWalls,
                        );
                    }

                    if draw_tracers {
                        if let Some(origin) = tracer_start {
                            let tracer_col = with_alpha(color, 0xCC);
                            push_line_safe(
                                &mut lines,
                                line_budget,
                                origin,
                                center,
                                tracer_col,
                                1.4,
                                WorldDepth::ThroughWalls,
                            );
                        }
                    }
                }
            }
        }
    }

    // 3. Cached Block ESP (ore_esp, chest_esp, end_portal_esp, xray, block_esp, structure_esp)
    if block_esp_any {
        for entry in &state.cached_esp_blocks {
            let min = [entry.pos[0] as f64, entry.pos[1] as f64, entry.pos[2] as f64];
            let max = [min[0] + 1.0, min[1] + 1.0, min[2] + 1.0];
            push_box_lines(
                &mut lines,
                line_budget,
                min,
                max,
                entry.color,
                1.7,
                WorldDepth::ThroughWalls,
            );
            if entry.filled {
                let fill = with_alpha(entry.color, 0x30);
                push_box_quads(
                    &mut quads,
                    quad_budget,
                    min,
                    max,
                    fill,
                    WorldDepth::ThroughWalls,
                );
            }
        }
    }

    // 4. Trails (fading glowing 3D ribbon behind the player)
    if trails_on {
        let count = state.trail_points.len();
        for i in 1..count {
            let a = state.trail_points[i - 1];
            let b = state.trail_points[i];
            let t = i as f32 / (count - 1).max(1) as f32;
            let alpha = (24.0 + t * 231.0).round().clamp(16.0, 255.0) as u8;
            let width = 1.2 + t * 2.0;
            let col = with_alpha(theme.accent, alpha);
            push_line_safe(&mut lines, line_budget, a, b, col, width, WorldDepth::Tested);

            // Soft secondary elevated ribbon rail for neon glow depth
            let glow_alpha = (alpha as f32 * 0.42) as u8;
            let glow_col = with_alpha(theme.accent, glow_alpha);
            push_line_safe(
                &mut lines,
                line_budget,
                [a[0], a[1] + 0.08, a[2]],
                [b[0], b[1] + 0.08, b[2]],
                glow_col,
                (width * 0.65).max(1.0),
                WorldDepth::Tested,
            );
        }
    }

    // 5. Waypoints (3D anchor box + tall vertical beacon beam)
    if waypoints_on {
        for (_name, pos, color) in &state.waypoints {
            if !is_finite_vec3(*pos) {
                continue;
            }
            let [wx, wy, wz] = *pos;
            let col = if (*color >> 24) == 0 {
                with_alpha(*color, 0xFF)
            } else {
                *color
            };

            // Ground anchor box
            let box_min = [wx - 0.4, wy, wz - 0.4];
            let box_max = [wx + 0.4, wy + 0.8, wz + 0.4];
            push_box_lines(
                &mut lines,
                line_budget,
                box_min,
                box_max,
                col,
                2.0,
                WorldDepth::ThroughWalls,
            );
            push_box_quads(
                &mut quads,
                quad_budget,
                box_min,
                box_max,
                with_alpha(col, 0x38),
                WorldDepth::ThroughWalls,
            );

            // Tall beacon pillar
            let beam_top = wy + 96.0;
            let r = 0.16;
            let beam_min = [wx - r, wy, wz - r];
            let beam_max = [wx + r, beam_top, wz + r];
            let beam_line_col = with_alpha(col, 0xD8);
            for (ox, oz) in [(-r, -r), (r, -r), (r, r), (-r, r)] {
                push_line_safe(
                    &mut lines,
                    line_budget,
                    [wx + ox, wy, wz + oz],
                    [wx + ox, beam_top, wz + oz],
                    beam_line_col,
                    1.6,
                    WorldDepth::ThroughWalls,
                );
            }
            push_box_quads(
                &mut quads,
                quad_budget,
                beam_min,
                beam_max,
                with_alpha(col, 0x26),
                WorldDepth::ThroughWalls,
            );
        }
    }

    if !lines.is_empty() {
        let _ = event.draw.lines(&lines);
    }
    if !quads.is_empty() {
        let _ = event.draw.quads(&quads);
    }
}

/// Real 2D HUD rendering pass (`Hooks::gui_render_post`).
pub fn handle_gui_render_post(
    host: &dyn ClientHost,
    event: &mut GuiRenderPostEvent<'_>,
    state: &mut DytonState,
) {
    let size = event.batch.size();
    if size[0].is_finite() && size[1].is_finite() && size[0] > 0.0 && size[1] > 0.0 {
        state.gui.last_screen_size = size;
    }

    if event.gui_hidden || !host.playing() || state.konami_stealth {
        return;
    }

    font::sync_active_font(state);

    let now_ms = host.millis();
    state.prune_notifications(now_ms, NOTIFICATION_TTL_MS);

    let [sw, sh] = size;
    let theme = state.current_theme();
    let cam = host.camera();

    // Prism Liquid Glass HUD parameters (live-controlled via `click_gui` settings)
    let hud_prism = state.get_bool("click_gui", "hud_prism_glass", true);
    let prism_intensity = if hud_prism {
        state.get_float("click_gui", "prism_intensity", 1.0).clamp(0.0, 1.8) as f32
    } else {
        0.0
    };
    let prism_speed = state.get_float("click_gui", "prism_speed", 1.0).clamp(0.0, 3.0) as f32;
    let prism_time = (now_ms as f32 * 0.001) * prism_speed;

    // Update live target snapshot from crosshair entity if hovering one
    refresh_live_target(host, state, cam.as_ref(), now_ms);

    // Reset recorded HUD bounding boxes for this frame (used by interactive `hud_editor`)
    if let Ok(mut store) = hud_rects_store().lock() {
        store.clear();
    }

    // 0. WorldTheme subtle sky tint gradient along the upper horizon
    if state.is_enabled("world_theme") && !state.gui.open {
        let sky = state.get_color("world_theme", "sky_color", 0xFF1A_1B3A);
        let top = with_alpha(sky, 0x38);
        event
            .batch
            .fill_gradient([0.0, 0.0, sw, (sh * 0.28).max(40.0)], top, 0x0000_0000);
    }

    // 1. 3D World-Anchored Overhead Player Info Cards & Waypoint Labels
    if state.is_enabled("nametags") {
        draw_nametags(
            host,
            event.batch,
            state,
            sw,
            sh,
            cam.as_ref(),
            theme,
            prism_time,
            prism_intensity,
            now_ms,
        );
    }
    if state.is_enabled("waypoints") && !state.waypoints.is_empty() {
        draw_waypoint_labels(host, event.batch, state, sw, sh, cam.as_ref());
    }

    // 1b. Skyrim/Apex Top-Center Prism Liquid Glass Compass HUD (with live Waypoints!)
    if state.is_enabled("coords_hud") && state.get_bool("coords_hud", "compass", true) {
        if let Some(ref c) = cam {
            let [ox, oy] = hud_offset(state, "compass");
            draw_compass_hud(
                event.batch,
                sw,
                c,
                state,
                theme,
                ox,
                oy,
                prism_time,
                prism_intensity,
            );
        }
    }

    // 2. Watermark (top-left Prism Liquid Glass pill)
    let mut left_cursor_y = 8.0_f32;
    if state.is_enabled("watermark") {
        let title = format!(
            "DYTON PRO+ v2.1  |  [RShift] Menü  |  {} FPS",
            state.current_fps
        );
        let tw = event.batch.styled_text_width(&title) + 20.0;
        let [ox, oy] = hud_offset(state, "watermark");
        let wx = (8.0 + ox).clamp(2.0, (sw - tw - 2.0).max(2.0));
        let wy = (left_cursor_y + oy).clamp(2.0, (sh - 23.0).max(2.0));
        draw_hud_card(
            event.batch,
            wx,
            wy,
            tw,
            21.0,
            theme,
            true,
            prism_time,
            prism_intensity,
        );
        event
            .batch
            .styled_text(&title, [wx + 9.0, wy + 6.0], theme.accent, true);
        record_hud_rect("watermark", "Filigran", [wx, wy, tw, 21.0]);
        left_cursor_y += 26.0;
    }

    // 3. FPS, Speed, TPS & Perf Monitor telemetry Prism Liquid Glass strip
    let show_fps = state.is_enabled("fps_hud");
    let show_speed = state.is_enabled("speed_meter");
    let show_tps = state.is_enabled("tps_hud");
    let show_perf = state.is_enabled("perf_monitor");
    if show_fps || show_speed || show_tps || show_perf {
        let mut parts: Vec<String> = Vec::with_capacity(4);
        if show_fps {
            parts.push(format!("FPS: {}", state.current_fps));
        }
        if show_speed {
            parts.push(format!("Hız: {:.2} b/s", state.bps_speed));
        }
        if show_tps {
            parts.push(format!("TPS: {:.1}", state.server_tps));
        }
        if show_perf {
            parts.push(format!(
                "Kare: {:.1}ms | MSPT: {:.1}ms",
                state.last_frame_delta_ms, state.server_mspt
            ));
        }
        let line = parts.join("  |  ");
        let w = event.batch.styled_text_width(&line) + 16.0;
        let [ox, oy] = hud_offset(state, "telemetry");
        let tx = (8.0 + ox).clamp(2.0, (sw - w - 2.0).max(2.0));
        let ty = (left_cursor_y + oy).clamp(2.0, (sh - 19.0).max(2.0));
        draw_hud_card(
            event.batch,
            tx,
            ty,
            w,
            17.0,
            theme,
            false,
            prism_time + 0.18,
            prism_intensity,
        );
        event
            .batch
            .styled_text(&line, [tx + 8.0, ty + 4.5], theme.text, true);
        record_hud_rect("telemetry", "FPS/Hız/TPS", [tx, ty, w, 17.0]);
        left_cursor_y += 22.0;
    }

    // 3b. Compact Inventory HUD summary if enabled
    if state.is_enabled("inventory_hud") {
        if let Some(lp) = host.local_player() {
            if let Some(inv) = lp.inventory(host) {
                let used = inv.len();
                let line = format!("Envanter: {used} eşya");
                let w = event.batch.styled_text_width(&line) + 16.0;
                let [ox, oy] = hud_offset(state, "inventory");
                let ix = (8.0 + ox).clamp(2.0, (sw - w - 2.0).max(2.0));
                let iy = (left_cursor_y + oy).clamp(2.0, (sh - 18.0).max(2.0));
                draw_hud_card(
                    event.batch,
                    ix,
                    iy,
                    w,
                    16.0,
                    theme,
                    false,
                    prism_time + 0.34,
                    prism_intensity,
                );
                event
                    .batch
                    .styled_text(&line, [ix + 8.0, iy + 4.0], theme.text, true);
                record_hud_rect("inventory", "Envanter", [ix, iy, w, 16.0]);
                left_cursor_y += 21.0;
            }
        }
    }

    // 4. Keystrokes HUD (live Prism Liquid Glass W/A/S/D/SPACE keys)
    if state.is_enabled("keystrokes_hud") {
        let [ox, oy] = hud_offset(state, "keystrokes");
        let kx = (8.0 + ox).clamp(2.0, (sw - 74.0).max(2.0));
        let ky = (left_cursor_y + oy).clamp(2.0, (sh - 70.0).max(2.0));
        let ks_h = draw_keystrokes(
            event.batch,
            kx,
            ky,
            state,
            theme,
            prism_time,
            prism_intensity,
        );
        record_hud_rect("keystrokes", "Tuş Göstergesi", [kx, ky, 72.0, ks_h]);
        left_cursor_y += ks_h + 8.0;
    }

    // 5. Radar HUD (2D mini-radar rotated by player yaw)
    if state.is_enabled("radar_hud") {
        let sz = state.get_int("radar_hud", "size", 88).clamp(60, 140) as f32;
        let [ox, oy] = hud_offset(state, "radar");
        let rx = (8.0 + ox).clamp(2.0, (sw - sz - 2.0).max(2.0));
        let ry = (left_cursor_y + oy).clamp(2.0, (sh - sz - 2.0).max(2.0));
        draw_radar_hud(
            host,
            event.batch,
            rx,
            ry,
            state,
            cam.as_ref(),
            theme,
            prism_time,
            prism_intensity,
        );
        record_hud_rect("radar", "2B Radar", [rx, ry, sz, sz]);
        left_cursor_y += sz + 8.0;
    }

    // 5b. Live Linux MPRIS Now Playing Music Widget (Prism Liquid Glass card)
    if state.is_enabled("logo_widget") && state.get_bool("logo_widget", "now_playing", true) {
        if let Some(media) = read_now_playing_nonblocking() {
            let [ox, oy] = hud_offset(state, "now_playing");
            draw_now_playing_hud(
                event.batch,
                8.0 + ox,
                left_cursor_y + oy,
                sw,
                sh,
                &media,
                theme,
                prism_time,
                prism_intensity,
            );
        }
    }

    // 6. Array List (top-right, sorted descending by pixel width)
    if state.is_enabled("array_list") {
        draw_array_list(
            event.batch,
            state,
            sw,
            sh,
            theme,
            prism_time,
            prism_intensity,
        );
    }

    // 7. Coords HUD (bottom-left: Overworld + Nether + Facing)
    if state.is_enabled("coords_hud") {
        if let Some(ref c) = cam {
            let [cx, cy, cz] = c.position;
            let dir = facing_direction(c.yaw);
            let is_nether = c.dimension.contains("nether");
            let coord_text = if is_nether {
                format!(
                    "XYZ: {:.1}, {:.1}, {:.1}  [{}]  |  OW: {:.0}, {:.0}",
                    cx,
                    cy,
                    cz,
                    dir,
                    cx * 8.0,
                    cz * 8.0
                )
            } else {
                format!(
                    "XYZ: {:.1}, {:.1}, {:.1}  [{}]  |  Nether: {:.0}, {:.0}",
                    cx,
                    cy,
                    cz,
                    dir,
                    cx / 8.0,
                    cz / 8.0
                )
            };
            let tw = event.batch.styled_text_width(&coord_text) + 18.0;
            let [ox, oy] = hud_offset(state, "coords");
            let cx_hud = (8.0 + ox).clamp(2.0, (sw - tw - 2.0).max(2.0));
            let y = ((sh - 25.0).max(32.0) + oy).clamp(2.0, (sh - 20.0).max(2.0));
            draw_hud_card(
                event.batch,
                cx_hud,
                y,
                tw,
                18.0,
                theme,
                true,
                prism_time + 0.52,
                prism_intensity,
            );
            event
                .batch
                .styled_text(&coord_text, [cx_hud + 8.0, y + 4.8], theme.text, true);
            record_hud_rect("coords", "Koordinatlar", [cx_hud, y, tw, 18.0]);
        }
    }

    // 8. Armor HUD (compact equipped armor indicator above coords if enabled)
    if state.is_enabled("armor_hud") {
        draw_armor_hud(
            host,
            event.batch,
            sw,
            sh,
            theme,
            prism_time,
            prism_intensity,
        );
    }

    // 9. Target HUD (live crosshair / combat target card near center-right)
    if state.is_enabled("target_hud") {
        if let Some(ref target) = state.last_target {
            if now_ms.saturating_sub(target.updated_ms) <= TARGET_HUD_HOLD_MS {
                draw_target_hud(
                    event.batch,
                    target,
                    sw,
                    sh,
                    theme,
                    prism_time,
                    prism_intensity,
                );
            }
        }
    }

    // 10. Custom Crosshair+ & Timed X Hit Marker
    if state.is_enabled("crosshair_plus") {
        draw_crosshair_plus(event.batch, sw * 0.5, sh * 0.5, state.bps_speed, theme);
    }
    if state.is_enabled("hit_marker") && state.hit_marker_until_ms > now_ms {
        let remain = (state.hit_marker_until_ms - now_ms) as f32;
        let alpha_t = (remain / 220.0).clamp(0.0, 1.0);
        draw_hit_marker(event.batch, sw * 0.5, sh * 0.5, alpha_t);
    }

    // 11. Notifications Toast Stack (bottom-right Prism Liquid Glass toasts)
    if state.is_enabled("notifications") && !state.notifications.is_empty() {
        draw_notifications(
            event.batch,
            state,
            sw,
            sh,
            now_ms,
            theme,
            prism_time,
            prism_intensity,
        );
    }
}

/// `Hooks::compute_fov`: applies `fov_modifier` multiplier safely within Horizon's `1..=179` range.
pub fn handle_compute_fov(
    _host: &dyn ClientHost,
    event: &mut ComputeFovEvent,
    state: &DytonState,
) {
    if state.konami_stealth || !state.is_enabled("fov_modifier") {
        return;
    }
    let mult = state.get_float("fov_modifier", "multiplier", 1.15) as f32;
    let next = event.degrees * mult;
    if next.is_finite() {
        event.degrees = next.clamp(30.0, 150.0);
    }
}

fn custom_sky_fog_rgb(state: &DytonState) -> [f32; 3] {
    match state.get_str("custom_sky", "style", "aurora") {
        "solar_system" => [0.04, 0.44, 0.14],  // cosmic emerald-green signature -> GPU WGSL 7-Planet Solar System
        "blood_eclipse" => [0.46, 0.03, 0.04], // deep crimson-obsidian signature -> GPU WGSL Blood Eclipse
        "saturn" => [0.42, 0.36, 0.04],        // golden-ochre signature -> GPU WGSL Ringed Saturn + Milky Way
        "black_hole" => [0.36, 0.14, 0.03],    // warm amber-copper signature -> GPU WGSL Gargantua Black Hole
        "nebula" => [0.28, 0.04, 0.42],
        "plasma" => [0.004, 0.012, 0.025],
        _ => [0.04, 0.72, 0.84], // luminous cyan-aurora horizon (matches GPU WGSL sky auto-sync in sRGB & linear)
    }
}

/// Lock-free atomic cache of the last active custom fog RGB signature so `compute_fog_color`
/// NEVER drops a single frame (zero sky flicker even under re-entrant or cross-thread lock events).
static CACHED_FOG_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CACHED_FOG_R: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static CACHED_FOG_G: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static CACHED_FOG_B: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Fallback called by `lib.rs` if `compute_fog_color` cannot acquire `DytonState` immediately.
pub fn apply_cached_fog_color(event: &mut ComputeFogColorEvent<'_>) {
    use std::sync::atomic::Ordering;
    if CACHED_FOG_ACTIVE.load(Ordering::Relaxed) {
        *event.rgb = [
            f32::from_bits(CACHED_FOG_R.load(Ordering::Relaxed)),
            f32::from_bits(CACHED_FOG_G.load(Ordering::Relaxed)),
            f32::from_bits(CACHED_FOG_B.load(Ordering::Relaxed)),
        ];
    }
}

/// `Hooks::compute_fog_color`: applies `world_theme` or `custom_sky` matching horizon color.
pub fn handle_compute_fog_color(
    _host: &dyn ClientHost,
    event: &mut ComputeFogColorEvent<'_>,
    state: &DytonState,
) {
    use std::sync::atomic::Ordering;
    if state.konami_stealth {
        CACHED_FOG_ACTIVE.store(false, Ordering::Relaxed);
        return;
    }
    if state.is_enabled("world_theme") {
        let color = state.get_color("world_theme", "fog_color", 0xFF00_F5D4);
        let rgb = argb_to_rgb_f32(color);
        *event.rgb = rgb;
        CACHED_FOG_R.store(rgb[0].to_bits(), Ordering::Relaxed);
        CACHED_FOG_G.store(rgb[1].to_bits(), Ordering::Relaxed);
        CACHED_FOG_B.store(rgb[2].to_bits(), Ordering::Relaxed);
        CACHED_FOG_ACTIVE.store(true, Ordering::Relaxed);
    } else if state.is_enabled("custom_sky") {
        let rgb = custom_sky_fog_rgb(state);
        *event.rgb = rgb;
        CACHED_FOG_R.store(rgb[0].to_bits(), Ordering::Relaxed);
        CACHED_FOG_G.store(rgb[1].to_bits(), Ordering::Relaxed);
        CACHED_FOG_B.store(rgb[2].to_bits(), Ordering::Relaxed);
        CACHED_FOG_ACTIVE.store(true, Ordering::Relaxed);
    } else {
        CACHED_FOG_ACTIVE.store(false, Ordering::Relaxed);
    }
}

/// `Hooks::render_fog`: pushes fog distances far back for `no_weather` / `fullbright` / `custom_sky`
/// and harmonizes color for `world_theme` or `custom_sky`.
pub fn handle_render_fog(
    _host: &dyn ClientHost,
    event: &mut RenderFogEvent<'_>,
    state: &DytonState,
) {
    if state.konami_stealth {
        return;
    }

    let clear_fog = state.is_enabled("no_weather")
        || state.is_enabled("custom_sky")
        || (state.is_enabled("fullbright") && state.get_bool("fullbright", "clear_fog", true));

    if clear_fog {
        let gamma_scale = if state.is_enabled("fullbright") {
            (state.get_float("fullbright", "gamma", 10.0) / 10.0).clamp(0.5, 2.0) as f32
        } else {
            1.0
        };
        let near_push = 512.0 * gamma_scale;
        let far_push = 1024.0 * gamma_scale;
        event.fog.environmental_start = event.fog.environmental_start.max(near_push);
        event.fog.environmental_end = event.fog.environmental_end.max(far_push);
        event.fog.render_distance_start = event.fog.render_distance_start.max(near_push);
        event.fog.render_distance_end = event.fog.render_distance_end.max(far_push);
        event.fog.sky_end = event.fog.sky_end.max(far_push);
        event.fog.cloud_end = event.fog.cloud_end.max(far_push);
    }

    if state.is_enabled("world_theme") {
        let color = state.get_color("world_theme", "fog_color", 0xFF00_F5D4);
        let [r, g, b] = argb_to_rgb_f32(color);
        event.fog.color[0] = r;
        event.fog.color[1] = g;
        event.fog.color[2] = b;
    } else if state.is_enabled("custom_sky") {
        let [r, g, b] = custom_sky_fog_rgb(state);
        event.fog.color[0] = r;
        event.fog.color[1] = g;
        event.fog.color[2] = b;
    }
}

/// `Hooks::camera_submersion`: clears underwater/lava/powder-snow fog overlay for
/// `no_weather` and `fullbright`.
pub fn handle_camera_submersion(
    _host: &dyn ClientHost,
    event: &mut CameraSubmersionEvent<'_>,
    state: &DytonState,
) {
    if state.konami_stealth {
        return;
    }
    let clear = state.is_enabled("no_weather")
        || (state.is_enabled("fullbright") && state.get_bool("fullbright", "clear_fog", true));
    if clear && *event.fog_type != FogType::Atmospheric {
        *event.fog_type = FogType::Atmospheric;
    }
}

/// `Hooks::camera_distance`: decoupled from `fov_modifier` so changing FOV does not unexpectedly
/// alter third-person (F5) camera distance.
pub fn handle_camera_distance(
    _host: &dyn ClientHost,
    _event: &mut CameraDistanceEvent<'_>,
    _state: &DytonState,
) {
}

// ============================================================================
// Block scanner & entity classification helpers
// ============================================================================

#[derive(Debug, Clone, Copy)]
struct BlockScanFlags {
    ore_esp: bool,
    ore_filled: bool,
    chest_esp: bool,
    chest_filled: bool,
    portal_esp: bool,
    portal_filled: bool,
    xray: bool,
    xray_filled: bool,
    block_esp: bool,
    block_filled: bool,
    structure_esp: bool,
    structure_filled: bool,
    max_radius: i32,
}

impl BlockScanFlags {
    fn from_state(state: &DytonState) -> Self {
        let ore_esp = state.is_enabled("ore_esp");
        let chest_esp = state.is_enabled("chest_esp");
        let portal_esp = state.is_enabled("end_portal_esp");
        let xray = state.is_enabled("xray");
        let block_esp = state.is_enabled("block_esp");
        let structure_esp = state.is_enabled("structure_esp");

        let mut max_radius = 14_i32;
        for (on, id) in [
            (ore_esp, "ore_esp"),
            (chest_esp, "chest_esp"),
            (portal_esp, "end_portal_esp"),
            (xray, "xray"),
            (block_esp, "block_esp"),
            (structure_esp, "structure_esp"),
        ] {
            if on {
                let r = state.get_int(id, "scan_radius", 16) as i32;
                if r > max_radius {
                    max_radius = r;
                }
            }
        }

        Self {
            ore_esp,
            ore_filled: state.get_bool("ore_esp", "filled", false),
            chest_esp,
            chest_filled: state.get_bool("chest_esp", "filled", false),
            portal_esp,
            portal_filled: state.get_bool("end_portal_esp", "filled", true),
            xray,
            xray_filled: state.get_bool("xray", "filled", false),
            block_esp,
            block_filled: state.get_bool("block_esp", "filled", false),
            structure_esp,
            structure_filled: state.get_bool("structure_esp", "filled", true),
            max_radius,
        }
    }

    #[inline]
    fn any_enabled(&self) -> bool {
        self.ore_esp
            || self.chest_esp
            || self.portal_esp
            || self.xray
            || self.block_esp
            || self.structure_esp
    }

    #[inline]
    fn flags_mask(&self) -> u16 {
        let mut m = 0u16;
        if self.ore_esp { m |= 1 << 0; }
        if self.ore_filled { m |= 1 << 1; }
        if self.chest_esp { m |= 1 << 2; }
        if self.chest_filled { m |= 1 << 3; }
        if self.portal_esp { m |= 1 << 4; }
        if self.portal_filled { m |= 1 << 5; }
        if self.xray { m |= 1 << 6; }
        if self.xray_filled { m |= 1 << 7; }
        if self.block_esp { m |= 1 << 8; }
        if self.block_filled { m |= 1 << 9; }
        if self.structure_esp { m |= 1 << 10; }
        if self.structure_filled { m |= 1 << 11; }
        m
    }
}

#[allow(dead_code)]
fn classify_esp_block(
    block_id: &str,
    pos: [i32; 3],
    flags: &BlockScanFlags,
) -> Option<EspBlockEntry> {
    // Fast skip for common terrain/air
    if block_id.is_empty()
        || block_id == "minecraft:air"
        || block_id == "minecraft:cave_air"
        || block_id == "minecraft:stone"
        || block_id == "minecraft:deepslate"
        || block_id == "minecraft:dirt"
        || block_id == "minecraft:grass_block"
        || block_id == "minecraft:netherrack"
        || block_id == "minecraft:water"
    {
        return None;
    }

    if flags.ore_esp || flags.xray {
        let ore_color = if block_id.contains("diamond_ore") {
            Some(0xFF00_F5D4)
        } else if block_id.contains("emerald_ore") {
            Some(0xFF10_B981)
        } else if block_id.contains("ancient_debris") {
            Some(0xFFFF_3B5C)
        } else if block_id.contains("gold_ore") {
            Some(0xFFF5_9E0B)
        } else if block_id.contains("redstone_ore") {
            Some(0xFFEF_4444)
        } else if block_id.contains("lapis_ore") {
            Some(0xFF3B_82F6)
        } else if block_id.contains("iron_ore") {
            Some(0xFFE2_E8F0)
        } else if flags.ore_esp && (block_id.contains("_ore") || block_id.contains("amethyst_cluster")) {
            Some(0xFF94_A3B8)
        } else {
            None
        };
        if let Some(color) = ore_color {
            return Some(EspBlockEntry {
                pos,
                color,
                filled: (flags.ore_esp && flags.ore_filled) || (flags.xray && flags.xray_filled),
                category: if flags.xray { "xray" } else { "ore" },
            });
        }
    }

    if flags.chest_esp {
        let chest_color = if block_id.contains("ender_chest") {
            Some(0xFFA8_55F7)
        } else if block_id.contains("shulker_box") {
            Some(0xFFFF_007F)
        } else if block_id.contains("chest") || block_id.contains("barrel") {
            Some(0xFFF5_9E0B)
        } else {
            None
        };
        if let Some(color) = chest_color {
            return Some(EspBlockEntry {
                pos,
                color,
                filled: flags.chest_filled,
                category: "chest",
            });
        }
    }

    if flags.portal_esp {
        if block_id.contains("end_portal")
            || block_id.contains("nether_portal")
            || block_id.contains("end_gateway")
        {
            return Some(EspBlockEntry {
                pos,
                color: 0xFF9B_5DE5,
                filled: flags.portal_filled,
                category: "portal",
            });
        }
    }

    if flags.structure_esp {
        if block_id.contains("spawner")
            || block_id.contains("vault")
            || block_id.contains("beacon")
            || block_id.contains("conduit")
            || block_id.contains("enchanting_table")
            || block_id.contains("lodestone")
            || block_id.contains("dragon_egg")
        {
            return Some(EspBlockEntry {
                pos,
                color: 0xFFEC_4899,
                filled: flags.structure_filled,
                category: "structure",
            });
        }
    }

    if flags.block_esp {
        if block_id.contains("obsidian")
            || block_id.contains("respawn_anchor")
            || block_id.contains("tnt")
            || block_id.contains("anvil")
            || block_id.contains("brewing_stand")
            || block_id.contains("hopper")
            || block_id.contains("_bed")
        {
            return Some(EspBlockEntry {
                pos,
                color: 0xFF38_BDF8,
                filled: flags.block_filled,
                category: "block",
            });
        }
    }

    None
}

/// Queries entities around `center` within `radius` using `entities_in` (works on BOTH
/// client & server!) and falls back to `all_entities`.
fn query_nearby_entities(
    host: &dyn ClientHost,
    level: LevelRef,
    center: [f64; 3],
    radius: f64,
) -> Vec<EntityRef> {
    let min = [center[0] - radius, center[1] - radius, center[2] - radius];
    let max = [center[0] + radius, center[1] + radius, center[2] + radius];
    level
        .entities_in(host, min, max)
        .or_else(|| level.all_entities(host))
        .unwrap_or_default()
}

/// Classifies an entity into Friend / Player / Hostile / Passive / Other.
/// Uses `state.server_entity_cache` first (authoritative singleplayer/modded server),
/// then `EntityRef::kind`, then `EntityRef::name` + `bounding_box` on remote multiplayer clients
/// (never gating on `host.living(other)` which returns `None` for non-local entities on ClientHost).
fn classify_entity(host: &dyn ClientHost, ent: EntityRef, state: &DytonState) -> EntityKindGroup {
    let name_opt = ent.name(host);
    if let Some(ref name) = name_opt {
        if state.is_friend(name) {
            return EntityKindGroup::Friend;
        }
    }

    if let Some(meta) = state.server_entity_cache.get(&ent.id()) {
        if !meta.is_living {
            return EntityKindGroup::Other;
        }
        if meta.is_player {
            return EntityKindGroup::Player;
        }
        if meta.is_hostile {
            return EntityKindGroup::Hostile;
        }
        return EntityKindGroup::Passive;
    }

    if let Some(kind_key) = ent.kind(host) {
        let kind_id = kind_key.id(host);
        if !kind_id.is_empty() {
            return classify_entity_str(&kind_id, host.living(ent).is_some());
        }
    }

    let bounds = ent.bounding_box(host);
    let name_str = name_opt.as_deref().unwrap_or("");
    let is_living = host.living(ent).is_some()
        || !crate::features::combat::is_non_living_client_entity(name_str, bounds);
    if !name_str.is_empty() {
        return classify_entity_str(name_str, is_living);
    }

    if is_living {
        EntityKindGroup::Passive
    } else {
        EntityKindGroup::Other
    }
}

/// Pure string classifier (also unit-testable) for entity IDs or display names.
pub fn classify_entity_str(raw: &str, is_living: bool) -> EntityKindGroup {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("player") {
        return EntityKindGroup::Player;
    }

    const HOSTILES: &[&str] = &[
        "zombie", "skeleton", "creeper", "spider", "enderman", "blaze", "ghast", "pillager",
        "vindicator", "evoker", "ravager", "warden", "wither", "dragon", "slime", "magma",
        "witch", "phantom", "drowned", "husk", "stray", "piglin", "hoglin", "zoglin", "shulker",
        "guardian", "silverfish", "endermite", "vex", "breeze", "bogged", "creaking", "illusioner",
    ];
    if HOSTILES.iter().any(|h| lower.contains(h)) {
        return EntityKindGroup::Hostile;
    }

    const PASSIVES: &[&str] = &[
        "cow", "pig", "sheep", "chicken", "horse", "villager", "wolf", "cat", "rabbit", "bee",
        "fox", "llama", "donkey", "mule", "goat", "frog", "axolotl", "turtle", "squid", "dolphin",
        "golem", "allay", "camel", "sniffer", "armadillo", "bat", "parrot", "panda", "bear",
        "strider", "mooshroom", "ocelot", "cod", "salmon", "pufferfish", "fish", "trader",
        "tadpole", "armor stand", "armor_stand",
    ];
    if PASSIVES.iter().any(|p| lower.contains(p)) {
        return EntityKindGroup::Passive;
    }

    if is_living && !lower.is_empty() {
        // On remote clients, another player's `name()` is their username (not a vanilla mob name).
        EntityKindGroup::Player
    } else {
        EntityKindGroup::Other
    }
}

// ============================================================================
// 3D GPU Geometry Helpers
// ============================================================================

/// Computes a safe tracer start point slightly IN FRONT of the camera along the look vector
/// so tracer lines never clip or glitch behind the near plane.
pub fn tracer_origin(cam_pos: [f64; 3], yaw_deg: f32, pitch_deg: f32) -> [f64; 3] {
    let fwd = Vec3d::forward_from_angles(yaw_deg, pitch_deg);
    [
        cam_pos[0] + fwd.x * 0.35,
        cam_pos[1] + fwd.y * 0.35 - 0.04,
        cam_pos[2] + fwd.z * 0.35,
    ]
}

#[inline]
fn is_finite_vec3(v: [f64; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

#[inline]
fn dist_sq_3d(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

#[inline]
fn push_line_safe(
    out: &mut Vec<WorldLine>,
    budget: usize,
    from: [f64; 3],
    to: [f64; 3],
    color: u32,
    width: f32,
    depth: WorldDepth,
) {
    if out.len() >= budget {
        return;
    }
    if !is_finite_vec3(from) || !is_finite_vec3(to) || !width.is_finite() || width <= 0.0 {
        return;
    }
    out.push(WorldLine::new(from, to, color, width, depth));
}

fn push_box_lines(
    out: &mut Vec<WorldLine>,
    budget: usize,
    min: [f64; 3],
    max: [f64; 3],
    color: u32,
    width: f32,
    depth: WorldDepth,
) {
    if out.len() + 12 > budget {
        return;
    }
    if !is_finite_vec3(min) || !is_finite_vec3(max) || !width.is_finite() || width <= 0.0 {
        return;
    }
    let c = aabb_corners([min, max]);
    for (a, b) in BOX_EDGES {
        out.push(WorldLine::new(c[a], c[b], color, width, depth));
    }
}

fn push_box_quads(
    out: &mut Vec<WorldQuad>,
    budget: usize,
    min: [f64; 3],
    max: [f64; 3],
    color: u32,
    depth: WorldDepth,
) {
    if out.len() + 6 > budget {
        return;
    }
    if !is_finite_vec3(min) || !is_finite_vec3(max) {
        return;
    }
    let c = aabb_corners([min, max]);
    for [i0, i1, i2, i3] in BOX_FACES {
        out.push(WorldQuad::new([c[i0], c[i1], c[i2], c[i3]], color, depth));
    }
}

// ============================================================================
// 2D HUD Widgets
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn draw_hud_card(
    draw: &mut dyn DrawContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    theme: ThemePalette,
    left_accent: bool,
    prism_time: f32,
    prism_intensity: f32,
) {
    if prism_intensity > 0.02 {
        let accent2 = prism_secondary_accent(theme.accent);
        let radius = (h * 0.36).clamp(5.0, 9.0);
        draw_prism_liquid_panel(
            draw,
            x,
            y,
            w,
            h,
            radius,
            theme.background,
            theme.accent,
            accent2,
            prism_time,
            prism_intensity,
            1.0,
        );
        if left_accent {
            let bar_h = (h - 6.0).max(4.0);
            draw_rounded_rect_gradient(
                draw,
                x + 2.5,
                y + (h - bar_h) * 0.5,
                2.5,
                bar_h,
                1.25,
                theme.accent,
                accent2,
            );
        }
        return;
    }

    let top_bg = with_alpha(theme.panel, 0xCC);
    let bot_bg = with_alpha(theme.background, 0xDD);
    draw.fill_gradient([x, y, w, h], top_bg, bot_bg);
    // Subtle 1px outer frame
    draw.fill([x, y, w, 1.0], with_alpha(theme.accent, 0x44));
    draw.fill([x, y + h - 1.0, w, 1.0], 0x5500_0000);
    if left_accent {
        draw.fill([x, y, 2.5, h], theme.accent);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_array_list(
    draw: &mut dyn DrawContext,
    state: &DytonState,
    sw: f32,
    sh: f32,
    theme: ThemePalette,
    prism_time: f32,
    prism_intensity: f32,
) {
    let mut active: Vec<(&'static str, f32)> = state
        .modules
        .iter()
        .filter(|m| m.enabled)
        .map(|m| (m.name, draw.styled_text_width(m.name)))
        .collect();

    // Sort descending by exact pixel width, tie-break alphabetically for stable ordering.
    active.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(b.0))
    });

    let accent2 = prism_secondary_accent(theme.accent);
    let mut y = 40.0_f32;
    let row_h = 13.5_f32;
    for (idx, (name, text_w)) in active.into_iter().enumerate() {
        if y + row_h > sh - 52.0 {
            break;
        }
        let safe_w = text_w.max(name.chars().count() as f32 * 5.6);
        let box_w = safe_w + 15.0;
        let x = (sw - box_w - 8.0).max(8.0);
        let row_accent = shift_accent_brightness(theme.accent, idx);

        if prism_intensity > 0.02 {
            draw_rounded_rect_gradient(
                draw,
                x,
                y,
                box_w,
                row_h,
                4.0,
                with_alpha(theme.background, 0xA8),
                with_alpha(theme.panel, 0xBC),
            );
            draw.fill(
                [x + 4.0, y + 0.5, (box_w - 8.0).max(0.0), 1.0],
                with_alpha(0x00FF_FFFF, (26.0 * prism_intensity).min(46.0) as u8),
            );
            draw_rounded_rect_gradient(
                draw,
                x + box_w - 2.6,
                y + 1.5,
                2.4,
                row_h - 3.0,
                1.2,
                row_accent,
                accent2,
            );
            if idx == 0 {
                draw_prism_chromatic_border(
                    draw,
                    x,
                    y,
                    box_w,
                    row_h,
                    4.0,
                    0.9,
                    row_accent,
                    accent2,
                    prism_time,
                    prism_intensity * 0.75,
                    1.0,
                );
            }
        } else {
            draw.fill_gradient(
                [x, y, box_w, row_h],
                with_alpha(theme.background, 0xB8),
                with_alpha(theme.panel, 0xCC),
            );
            draw.fill([x + box_w - 2.5, y, 2.5, row_h], row_accent);
        }
        draw.styled_text(name, [x + 5.5, y + 2.5], row_accent, true);
        y += row_h + 1.5;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_keystrokes(
    draw: &mut dyn DrawContext,
    x: f32,
    y: f32,
    state: &DytonState,
    theme: ThemePalette,
    prism_time: f32,
    prism_intensity: f32,
) -> f32 {
    let ms = state.move_state;
    let w_on = ms.forward_key || ms.forward > 0.1;
    let s_on = ms.backward_key || ms.forward < -0.1;
    let a_on = ms.left_key || ms.strafe > 0.1;
    let d_on = ms.right_key || ms.strafe < -0.1;
    let sp_on = ms.jump;

    let key_s = 22.0_f32;
    let gap = 3.0_f32;

    draw_key_box(draw, x + key_s + gap, y, key_s, key_s, "W", w_on, theme, prism_time, prism_intensity);
    let row2 = y + key_s + gap;
    draw_key_box(draw, x, row2, key_s, key_s, "A", a_on, theme, prism_time + 0.15, prism_intensity);
    draw_key_box(draw, x + key_s + gap, row2, key_s, key_s, "S", s_on, theme, prism_time + 0.30, prism_intensity);
    draw_key_box(
        draw,
        x + (key_s + gap) * 2.0,
        row2,
        key_s,
        key_s,
        "D",
        d_on,
        theme,
        prism_time + 0.45,
        prism_intensity,
    );

    let row3 = row2 + key_s + gap;
    let space_w = key_s * 3.0 + gap * 2.0;
    let space_h = 15.0_f32;
    draw_key_box(draw, x, row3, space_w, space_h, "SPACE", sp_on, theme, prism_time + 0.60, prism_intensity);

    (row3 + space_h) - y
}

#[allow(clippy::too_many_arguments)]
fn draw_key_box(
    draw: &mut dyn DrawContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    pressed: bool,
    theme: ThemePalette,
    prism_time: f32,
    prism_intensity: f32,
) {
    if prism_intensity > 0.02 {
        let accent2 = prism_secondary_accent(theme.accent);
        let r = 5.5_f32.min(h * 0.45);
        if pressed {
            draw_rounded_rect_gradient(
                draw,
                x,
                y,
                w,
                h,
                r,
                with_alpha(theme.accent, 0xE6),
                with_alpha(accent2, 0xCC),
            );
            draw_prism_chromatic_border(
                draw,
                x,
                y,
                w,
                h,
                r,
                1.1,
                0xFFFF_FFFF,
                theme.accent,
                prism_time,
                prism_intensity,
                1.0,
            );
        } else {
            draw_prism_liquid_panel(
                draw,
                x,
                y,
                w,
                h,
                r,
                theme.background,
                theme.accent,
                accent2,
                prism_time,
                prism_intensity * 0.8,
                1.0,
            );
        }
    } else if pressed {
        draw.fill_gradient(
            [x, y, w, h],
            theme.accent,
            with_alpha(theme.accent, 0xCC),
        );
    } else {
        draw.fill_gradient(
            [x, y, w, h],
            with_alpha(theme.panel, 0xB8),
            with_alpha(theme.background, 0xCC),
        );
        draw.fill([x, y, w, 1.0], with_alpha(theme.accent, 0x44));
    }
    let tw = draw.styled_text_width(label);
    let tx = x + (w - tw) * 0.5;
    let ty = y + (h - 8.0) * 0.5;
    let fg = if pressed { 0xFF0D_1117 } else { theme.text };
    draw.styled_text(label, [tx, ty], fg, !pressed);
}

#[allow(clippy::too_many_arguments)]
fn draw_radar_hud(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    x: f32,
    y: f32,
    state: &DytonState,
    cam: Option<&mod_api::Camera>,
    theme: ThemePalette,
    prism_time: f32,
    prism_intensity: f32,
) {
    let size = state.get_int("radar_hud", "size", 88).clamp(60, 140) as f32;
    let range = state.get_float("radar_hud", "range", 48.0).clamp(16.0, 128.0);
    let half = size * 0.5;
    let cx = x + half;
    let cy = y + half;

    // Prism Liquid Glass radar frame or classic frame
    if prism_intensity > 0.02 {
        let accent2 = prism_secondary_accent(theme.accent);
        draw_prism_liquid_panel(
            draw,
            x,
            y,
            size,
            size,
            9.0,
            theme.background,
            theme.accent,
            accent2,
            prism_time + 0.25,
            prism_intensity,
            1.0,
        );
    } else {
        draw.fill_gradient(
            [x, y, size, size],
            with_alpha(theme.background, 0xCC),
            with_alpha(theme.panel, 0xD8),
        );
        draw.fill([x, y, size, 1.5], theme.accent);
        draw.fill([x, y + size - 1.0, size, 1.0], with_alpha(theme.accent, 0x66));
        draw.fill([x, y, 1.0, size], with_alpha(theme.accent, 0x66));
        draw.fill([x + size - 1.0, y, 1.0, size], with_alpha(theme.accent, 0x66));
    }

    // Crosshair grid lines
    draw.fill([cx - 0.5, y + 3.0, 1.0, size - 6.0], 0x33FF_FFFF);
    draw.fill([x + 3.0, cy - 0.5, size - 6.0, 1.0], 0x33FF_FFFF);

    // Plot nearby entities rotated by player yaw (UP = player facing direction)
    if let (Some(c), Some(lp)) = (cam, host.local_player()) {
        let self_id = lp.entity().id();
        if let Some(level) = lp.level(host) {
            let entities = query_nearby_entities(host, level, c.position, range);
            for ent in entities {
                if ent.id() == self_id {
                    continue;
                }
                let Some(pos) = ent.position(host) else {
                    continue;
                };
                if !is_finite_vec3(pos) {
                    continue;
                }
                let [rx, ry] = radar_project_offset(
                    pos[0] - c.position[0],
                    pos[2] - c.position[2],
                    c.yaw,
                    range,
                    half - 4.0,
                );
                let group = classify_entity(host, ent, state);
                let dot_color = group.default_color();
                let dot_s = if matches!(group, EntityKindGroup::Player | EntityKindGroup::Friend) {
                    4.0
                } else {
                    3.0
                };
                draw.fill(
                    [cx + rx - dot_s * 0.5, cy + ry - dot_s * 0.5, dot_s, dot_s],
                    dot_color,
                );
            }
        }
    }

    // Center player chevron / marker
    draw.fill([cx - 2.0, cy - 2.0, 4.0, 4.0], 0xFFFF_FFFF);
    draw.fill([cx - 1.0, cy - 4.0, 2.0, 2.0], theme.accent);
}

/// Projects world horizontal offset `(dx, dz)` onto local radar pixels `[-max_px, max_px]`
/// rotated by Minecraft/Horizon camera `yaw_deg` so UP (`-Y`) is forward.
pub fn radar_project_offset(
    dx: f64,
    dz: f64,
    yaw_deg: f32,
    range: f64,
    max_px: f32,
) -> [f32; 2] {
    let yaw_rad = (yaw_deg as f64).to_radians();
    // Forward unit vector in XZ: (-sin(yaw), cos(yaw))
    // Right unit vector in XZ: (-cos(yaw), -sin(yaw))
    let fx = -yaw_rad.sin();
    let fz = yaw_rad.cos();
    let rx_vec = -yaw_rad.cos();
    let rz_vec = -yaw_rad.sin();

    let local_right = dx * rx_vec + dz * rz_vec;
    let local_forward = dx * fx + dz * fz;

    let scale = (max_px as f64) / range.max(1.0);
    let px = (local_right * scale).clamp(-(max_px as f64), max_px as f64) as f32;
    let py = (-local_forward * scale).clamp(-(max_px as f64), max_px as f64) as f32;
    [px, py]
}

fn refresh_live_target(
    host: &dyn ClientHost,
    state: &mut DytonState,
    cam: Option<&mod_api::Camera>,
    now_ms: u64,
) {
    if !state.is_enabled("target_hud") {
        return;
    }
    let cam_pos = cam.map(|c| c.position).unwrap_or([0.0; 3]);

    // 1. Direct crosshair entity target takes top priority
    if let Some(CrosshairTarget::Entity { entity, point, .. }) = host.crosshair_target() {
        let self_id = host.local_player().map(|lp| lp.entity().id()).unwrap_or(0);
        if entity.id() != self_id {
            let name = entity.name(host).unwrap_or_else(|| "Hedef".to_string());
            let (hp, max_hp) = state
                .server_entity_cache
                .get(&entity.id())
                .filter(|m| m.is_living)
                .map(|m| (m.health, m.max_health.max(1.0)))
                .or_else(|| {
                    host.living(entity).map(|l| {
                        let h = l.health(host).unwrap_or(20.0);
                        let mh = l.max_health(host).unwrap_or(20.0).max(1.0);
                        (h, mh)
                    })
                })
                .unwrap_or((20.0, 20.0));
            let dist = dist_sq_3d(point, cam_pos).sqrt();
            state.last_target = Some(TargetSnapshot {
                entity_id: entity.id(),
                name,
                health: hp,
                max_health: max_hp,
                distance: dist,
                updated_ms: now_ms,
            });
            return;
        }
    }

    // 2. If no recent snapshot exists, try nearest living entity within 10 blocks
    let stale = state
        .last_target
        .as_ref()
        .map(|t| now_ms.saturating_sub(t.updated_ms) > TARGET_HUD_HOLD_MS)
        .unwrap_or(true);
    if !stale {
        return;
    }

    let Some(lp) = host.local_player() else { return };
    let self_id = lp.entity().id();
    let Some(level) = lp.level(host) else { return };
    let entities = query_nearby_entities(host, level, cam_pos, 10.0);
    let mut best: Option<(f64, EntityRef)> = None;
    for ent in entities {
        if ent.id() == self_id {
            continue;
        }
        let is_living_target = if let Some(meta) = state.server_entity_cache.get(&ent.id()) {
            meta.is_living && meta.alive && meta.health > 0.0
        } else if host.living(ent).is_some() {
            true
        } else {
            let n = ent.name(host).unwrap_or_default();
            !crate::features::combat::is_non_living_client_entity(&n, ent.bounding_box(host))
        };
        if !is_living_target {
            continue;
        }
        let Some(pos) = ent.position(host) else {
            continue;
        };
        let d_sq = dist_sq_3d(pos, cam_pos);
        if d_sq <= 100.0 && best.map(|(bd, _)| d_sq < bd).unwrap_or(true) {
            best = Some((d_sq, ent));
        }
    }
    if let Some((d_sq, ent)) = best {
        let name = ent.name(host).unwrap_or_else(|| "Varlık".to_string());
        let (hp, max_hp) = state
            .server_entity_cache
            .get(&ent.id())
            .filter(|m| m.is_living)
            .map(|m| (m.health, m.max_health.max(1.0)))
            .or_else(|| {
                host.living(ent).map(|l| {
                    (
                        l.health(host).unwrap_or(20.0),
                        l.max_health(host).unwrap_or(20.0).max(1.0),
                    )
                })
            })
            .unwrap_or((20.0, 20.0));
        state.last_target = Some(TargetSnapshot {
            entity_id: ent.id(),
            name,
            health: hp,
            max_health: max_hp,
            distance: d_sq.sqrt(),
            updated_ms: now_ms,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_target_hud(
    draw: &mut dyn DrawContext,
    target: &TargetSnapshot,
    sw: f32,
    sh: f32,
    theme: ThemePalette,
    prism_time: f32,
    prism_intensity: f32,
) {
    let dist_label = format!("{:.1}m", target.distance);
    let dw = draw.styled_text_width(&dist_label);
    let nw = draw.styled_text_width(&target.name);
    let card_w = (nw + dw + 28.0).clamp(152.0, 244.0);
    let card_h = 40.0_f32;
    let x = (sw * 0.5 + 22.0).min(sw - card_w - 10.0).max(10.0);
    let y = (sh * 0.5 + 16.0).min(sh - card_h - 32.0).max(10.0);

    draw_hud_card(
        draw,
        x,
        y,
        card_w,
        card_h,
        theme,
        true,
        prism_time + 0.12,
        prism_intensity,
    );

    draw.styled_text(&target.name, [x + 9.0, y + 6.5], theme.text, true);
    draw.styled_text(
        &dist_label,
        [x + card_w - dw - 8.0, y + 6.5],
        theme.accent,
        true,
    );

    let max_hp = target.max_health.max(1.0);
    let hp_ratio = (target.health / max_hp).clamp(0.0, 1.0);
    let bar_x = x + 9.0;
    let bar_y = y + 21.0;
    let bar_w = card_w - 18.0;
    let bar_h = 9.0;

    draw_rounded_rect(draw, bar_x, bar_y, bar_w, bar_h, 4.5, 0xAA16_2032);
    let hp_color = health_bar_color(hp_ratio);
    let filled_w = (bar_w * hp_ratio).max(0.0);
    if filled_w > 2.0 {
        draw_rounded_rect_gradient(
            draw,
            bar_x,
            bar_y,
            filled_w,
            bar_h,
            4.5,
            hp_color,
            with_alpha(hp_color, 0xCC),
        );
    }

    let hp_txt = format!("{:.1} / {:.0} HP", target.health.max(0.0), max_hp);
    draw.styled_text(&hp_txt, [bar_x + 4.0, bar_y + 1.0], 0xFFFF_FFFF, true);
}

/// Skyrim / Apex style top-center Prism Liquid Glass sliding compass bar with Waypoint markers.
#[allow(clippy::too_many_arguments)]
fn draw_compass_hud(
    draw: &mut dyn DrawContext,
    sw: f32,
    cam: &mod_api::Camera,
    state: &DytonState,
    theme: ThemePalette,
    ox: f32,
    oy: f32,
    prism_time: f32,
    prism_intensity: f32,
) {
    let bar_w = 248.0_f32.min((sw - 40.0).max(120.0));
    let bar_h = 22.0_f32;
    let x = (sw * 0.5 - bar_w * 0.5 + ox).clamp(4.0, (sw - bar_w - 4.0).max(4.0));
    let y = (8.0 + oy).clamp(2.0, 260.0);

    draw_hud_card(
        draw,
        x,
        y,
        bar_w,
        bar_h,
        theme,
        false,
        prism_time + 0.09,
        prism_intensity,
    );
    record_hud_rect("compass", "Pusula Barı", [x, y, bar_w, bar_h]);

    let yaw_deg = (cam.yaw as f32).rem_euclid(360.0);
    // In Minecraft: 0 = South (+Z), 90 = West (-X), 180 = North (-Z), 270 = East (+X)
    const MARKS: &[(f32, &str, bool)] = &[
        (0.0, "S", true),
        (45.0, "SW", false),
        (90.0, "W", true),
        (135.0, "NW", false),
        (180.0, "N", true),
        (225.0, "NE", false),
        (270.0, "E", true),
        (315.0, "SE", false),
    ];
    let fov_span = 140.0_f32;
    let cx = x + bar_w * 0.5;
    let clipped = draw.push_clip([x + 4.0, y + 1.0, (bar_w - 8.0).max(4.0), bar_h - 2.0]).is_ok();

    // Subtle 15-degree tick marks
    for deg_i in 0..24 {
        let deg = deg_i as f32 * 15.0;
        let mut diff = deg - yaw_deg;
        while diff > 180.0 { diff -= 360.0; }
        while diff < -180.0 { diff += 360.0; }
        if diff.abs() > fov_span * 0.52 {
            continue;
        }
        let mx = cx + (diff / (fov_span * 0.5)) * (bar_w * 0.46);
        let major = deg_i % 3 == 0;
        draw.fill(
            [mx, y + bar_h - if major { 5.0 } else { 3.5 }, 1.0, if major { 3.5 } else { 2.0 }],
            if major { 0x66FF_FFFF } else { 0x30FF_FFFF },
        );
    }

    // Cardinal & intercardinal labels
    for &(deg, lbl, cardinal) in MARKS {
        let mut diff = deg - yaw_deg;
        while diff > 180.0 { diff -= 360.0; }
        while diff < -180.0 { diff += 360.0; }
        if diff.abs() > fov_span * 0.50 {
            continue;
        }
        let mx = cx + (diff / (fov_span * 0.5)) * (bar_w * 0.46);
        let fade = (1.0 - (diff.abs() / (fov_span * 0.52)).powi(2)).clamp(0.15, 1.0);
        let lw = draw.styled_text_width(lbl);
        let base_c = if lbl == "N" {
            0xFFFF_5C7C
        } else if cardinal {
            0xFFFF_FFFF
        } else {
            0xFFB0_C2DB
        };
        draw.styled_text(
            lbl,
            [mx - lw * 0.5, y + 4.5],
            with_alpha(base_c, (fade * 255.0) as u8),
            cardinal,
        );
    }

    // Live saved Waypoints scrolling along the compass ribbon!
    for (_name, wpos, wcol) in &state.waypoints {
        if !is_finite_vec3(*wpos) {
            continue;
        }
        let dx = wpos[0] - cam.position[0];
        let dz = wpos[2] - cam.position[2];
        if dx * dx + dz * dz < 4.0 {
            continue;
        }
        // Minecraft yaw: atan2(-dx, dz) in degrees
        let wp_deg = ((-dx).atan2(dz).to_degrees() as f32).rem_euclid(360.0);
        let mut diff = wp_deg - yaw_deg;
        while diff > 180.0 { diff -= 360.0; }
        while diff < -180.0 { diff += 360.0; }
        if diff.abs() > fov_span * 0.48 {
            continue;
        }
        let mx = cx + (diff / (fov_span * 0.5)) * (bar_w * 0.46);
        draw.styled_text("★", [mx - 3.5, y + 10.5], with_alpha(*wcol, 0xFF), true);
    }

    if clipped {
        let _ = draw.pop_clip();
    }

    // Center accent pointer needle + live degree readout
    draw.fill([cx - 0.8, y + 1.0, 1.6, 4.0], theme.accent);
    let deg_str = format!("{}°", yaw_deg.round() as i32 % 360);
    let dw = draw.styled_text_width_scaled(&deg_str, 0.88);
    draw.styled_text_scaled(
        &deg_str,
        [cx - dw * 0.5, y + bar_h - 8.5],
        theme.accent,
        0.88,
        false,
    );
}

/// Live Linux MPRIS Now Playing Prism Liquid Glass card.
#[allow(clippy::too_many_arguments)]
fn draw_now_playing_hud(
    draw: &mut dyn DrawContext,
    x_raw: f32,
    y_raw: f32,
    sw: f32,
    sh: f32,
    media: &NowPlayingMedia,
    theme: ThemePalette,
    prism_time: f32,
    prism_intensity: f32,
) {
    let icon = if media.playing { "▸" } else { "||" };
    let title = if media.title.chars().count() > 24 {
        let s: String = media.title.chars().take(22).collect();
        format!("{icon} {s}..")
    } else {
        format!("{icon} {}", media.title)
    };
    let sub = if media.artist.is_empty() {
        "Medya Oynatıcı".to_string()
    } else if media.artist.chars().count() > 26 {
        let s: String = media.artist.chars().take(24).collect();
        format!("{s}..")
    } else {
        media.artist.clone()
    };
    let w = draw
        .styled_text_width(&title)
        .max(draw.styled_text_width_scaled(&sub, 0.88))
        .clamp(124.0, 210.0)
        + 18.0;
    let h = 32.0_f32;
    let x = x_raw.clamp(4.0, (sw - w - 4.0).max(4.0));
    let y = y_raw.clamp(4.0, (sh - h - 4.0).max(4.0));

    draw_hud_card(
        draw,
        x,
        y,
        w,
        h,
        theme,
        true,
        prism_time + 0.44,
        prism_intensity,
    );
    draw.styled_text(&title, [x + 9.0, y + 5.0], 0xFFFF_FFFF, false);
    draw.styled_text_scaled(&sub, [x + 9.0, y + 16.0], 0xFF94_A3B8, 0.88, false);
    let bw = (w - 18.0).max(10.0);
    draw_rounded_rect(draw, x + 9.0, y + h - 5.0, bw, 2.5, 1.25, 0x440A_0E1A);
    let accent2 = prism_secondary_accent(theme.accent);
    let fw = (bw * media.progress).max(2.0);
    draw_rounded_rect_gradient(draw, x + 9.0, y + h - 5.0, fw, 2.5, 1.25, theme.accent, accent2);
    record_hud_rect("now_playing", "Müzik (MPRIS)", [x, y, w, h]);
}

/// 3D World-Anchored Overhead Player Info Cards (`nametags`):
/// Floats directly in 3D world space above every player's head (and above the local player in F5!)
/// showing Name, Distance, HP bar, Armor points, Hunger, Held Item, and live Attack Cooldown!
#[allow(clippy::too_many_arguments)]
fn draw_nametags(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    state: &DytonState,
    sw: f32,
    sh: f32,
    cam: Option<&mod_api::Camera>,
    theme: ThemePalette,
    prism_time: f32,
    prism_intensity: f32,
    now_ms: u64,
) {
    let Some(lp) = host.local_player() else { return };
    let self_ent = lp.entity();
    let self_id = self_ent.id();
    let Some(level) = lp.level(host) else { return };
    let cam_pos = cam.map(|c| c.position).unwrap_or([0.0; 3]);
    let show_self_f5 = state.get_bool("nametags", "show_self_f5", true);
    let show_mobs = state.get_bool("nametags", "show_mobs", true);
    let card_scale = state.get_float("nametags", "card_scale", 1.0).clamp(0.75, 1.35) as f32;

    let mut entities = query_nearby_entities(host, level, cam_pos, 84.0);
    // Include local player in F5 3rd-person view so the player can inspect their own 3D overhead card!
    let in_f5 = self_ent
        .position(host)
        .map(|p| dist_sq_3d([p[0], p[1] + 1.62, p[2]], cam_pos) > 0.55)
        .unwrap_or(false);
    if show_self_f5 && in_f5 && !entities.iter().any(|e| e.id() == self_id) {
        entities.push(self_ent);
    }

    for ent in entities {
        let is_self = ent.id() == self_id;
        if is_self && !(show_self_f5 && in_f5) {
            continue;
        }
        let Some([min, max]) = ent.bounding_box(host) else {
            continue;
        };
        if !is_finite_vec3(min) || !is_finite_vec3(max) {
            continue;
        }

        let cx = (min[0] + max[0]) * 0.5;
        let cz = (min[2] + max[2]) * 0.5;
        let head_y = max[1] + 0.52;
        let dist = dist_sq_3d([cx, head_y, cz], cam_pos).sqrt();
        if dist > 84.0 {
            continue;
        }

        let Some(ndc) = host.project([cx, head_y, cz]) else {
            continue;
        };
        if !is_ndc_visible(ndc) {
            continue;
        }
        let Some([sx, sy]) = ndc_to_screen(ndc, sw, sh) else {
            continue;
        };

        let group = if is_self {
            EntityKindGroup::Player
        } else {
            classify_entity(host, ent, state)
        };
        let is_player_card = is_self || matches!(group, EntityKindGroup::Player | EntityKindGroup::Friend);
        if !is_player_card && !show_mobs {
            continue;
        }

        let accent = match group {
            EntityKindGroup::Player => theme.accent,
            _ => group.default_color(),
        };

        let raw_name = if is_self {
            state
                .local_player_name
                .clone()
                .or_else(|| ent.name(host))
                .unwrap_or_else(|| "Oyuncu".to_string())
        } else {
            ent.name(host).unwrap_or_else(|| "Varlık".to_string())
        };
        let masked_name = if state.is_enabled("name_protect")
            && state
                .local_player_name
                .as_deref()
                .map(|ln| ln.eq_ignore_ascii_case(&raw_name))
                .unwrap_or(false)
        {
            "DytonUser".to_string()
        } else {
            raw_name
        };
        let name = if matches!(group, EntityKindGroup::Friend) {
            format!("[DOST] {masked_name}")
        } else {
            masked_name
        };

        let server_meta = state.server_entity_cache.get(&ent.id());
        let (hp, max_hp) = if is_self {
            host.living(ent)
                .map(|l| {
                    (
                        l.health(host).unwrap_or(20.0),
                        l.max_health(host).unwrap_or(20.0).max(1.0),
                    )
                })
                .unwrap_or((20.0, 20.0))
        } else {
            server_meta
                .filter(|m| m.is_living && m.health.is_finite())
                .map(|m| (m.health, m.max_health.max(1.0)))
                .or_else(|| {
                    host.living(ent).and_then(|l| {
                        let h = l.health(host)?;
                        let mh = l.max_health(host).unwrap_or(20.0).max(1.0);
                        Some((h, mh))
                    })
                })
                .unwrap_or((20.0, 20.0))
        };

        if !is_player_card {
            // Compact Prism Liquid Glass 3D pill for non-player living mobs
            let label = format!("{name} | {hp:.0}/{max_hp:.0} HP | {dist:.1}m");
            let w = draw.styled_text_width(&label) + 12.0;
            let h = 16.0;
            let tx = (sx - w * 0.5).clamp(2.0, (sw - w - 2.0).max(2.0));
            let ty = (sy - h - 4.0).clamp(2.0, (sh - h - 2.0).max(2.0));
            draw_rounded_rect(draw, tx, ty, w, h, 4.5, 0xCC0C_111D);
            draw.fill([tx + 2.0, ty + 2.5, 2.0, h - 5.0], accent);
            draw.styled_text(&label, [tx + 6.5, ty + 3.0], accent, false);
            let ratio = (hp / max_hp).clamp(0.0, 1.0);
            draw_rounded_rect(draw, tx + 4.0, ty + h - 2.5, (w - 8.0) * ratio, 1.8, 0.9, health_bar_color(ratio));
            continue;
        }

        // === FULL 3D OVERHEAD PLAYER INFO CARD (Name, HP, Armor, Hunger, Held Item, Attack Cooldown) ===
        let (armor_pts, food_opt, held_name, cd_scale, cd_dur_sec) = if is_self {
            // Read live client+server local player stats
            let mut a_pts = state.local_server_snapshot.armor_points;
            let mut held_str = state.local_held_item.clone();
            if let Some(liv) = host.living(ent) {
                let mut client_pts: u8 = 0;
                for slot in [
                    EquipmentSlot::Head,
                    EquipmentSlot::Chest,
                    EquipmentSlot::Legs,
                    EquipmentSlot::Feet,
                ] {
                    if let Some(st) = liv.equipment(host, slot) {
                        if st.count() > 0 {
                            client_pts = client_pts
                                .saturating_add(crate::state::armor_points_for_item_id(&st.item().id(host)));
                        }
                    }
                }
                if client_pts > 0 || a_pts == 0 {
                    a_pts = client_pts.min(20);
                }
                if let Some(st) = liv.equipment(host, EquipmentSlot::MainHand) {
                    if st.count() > 0 {
                        held_str = crate::state::pretty_item_name(&st.item().id(host));
                    } else {
                        held_str = "Boş El".to_string();
                    }
                }
            }
            let food = lp
                .food(host)
                .map(|f| f.level)
                .or(state.local_server_snapshot.food_level);
            let w_sec = if state.local_server_snapshot.weapon_cooldown_sec > 0.05 {
                state.local_server_snapshot.weapon_cooldown_sec
            } else {
                0.625
            };
            let live_cd = lp
                .attack_strength_scale(host, 0.5)
                .or(state.local_server_snapshot.attack_strength_scale)
                .unwrap_or_else(|| {
                    let elapsed = now_ms.saturating_sub(state.last_attack_ms) as f32 * 0.001;
                    (elapsed / w_sec).clamp(0.0, 1.0)
                })
                .clamp(0.0, 1.0);
            (a_pts, food, held_str, live_cd, w_sec)
        } else {
            let mut a_pts = server_meta.map(|m| m.armor_points).unwrap_or(0);
            let mut held_str = server_meta
                .map(|m| m.held_item.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Boş El".to_string());
            let mut w_sec = server_meta
                .map(|m| m.weapon_cooldown_sec)
                .filter(|&v| v > 0.05)
                .unwrap_or(0.625);
            if let Some(liv) = host.living(ent) {
                let mut c_pts: u8 = 0;
                for slot in [
                    EquipmentSlot::Head,
                    EquipmentSlot::Chest,
                    EquipmentSlot::Legs,
                    EquipmentSlot::Feet,
                ] {
                    if let Some(st) = liv.equipment(host, slot) {
                        if st.count() > 0 {
                            c_pts = c_pts
                                .saturating_add(crate::state::armor_points_for_item_id(&st.item().id(host)));
                        }
                    }
                }
                if c_pts > 0 {
                    a_pts = c_pts.min(20);
                }
                if let Some(st) = liv.equipment(host, EquipmentSlot::MainHand) {
                    if st.count() > 0 {
                        let raw_id = st.item().id(host);
                        held_str = crate::state::pretty_item_name(&raw_id);
                        w_sec = crate::state::weapon_cooldown_seconds(&raw_id);
                    }
                }
            }
            let food = server_meta.and_then(|m| m.food_level);
            let cd = server_meta.map(|m| m.cooldown_scale).unwrap_or(1.0).clamp(0.0, 1.0);
            (a_pts, food, held_str, cd, w_sec)
        };

        let dist_lbl = if is_self {
            "F5".to_string()
        } else {
            format!("{dist:.1}m")
        };
        let hp_txt = format!("{hp:.1} / {max_hp:.0} HP");
        let armor_txt = format!("Zırh: {armor_pts}/20");
        let food_txt = match food_opt {
            Some(f) => format!("Açlık: {f}/20"),
            None => "Açlık: —".to_string(),
        };
        let rem_cd = ((1.0 - cd_scale) * cd_dur_sec).max(0.0);
        let cd_txt = if rem_cd <= 0.02 {
            "CD: HAZIR".to_string()
        } else {
            format!("CD: {rem_cd:.2}s")
        };
        let held_short = if held_name.chars().count() > 16 {
            let s: String = held_name.chars().take(14).collect();
            format!("El: {s}..")
        } else {
            format!("El: {held_name}")
        };

        let row1_w = draw.styled_text_width(&name) + draw.styled_text_width(&dist_lbl) + 26.0;
        let row3_w = draw.styled_text_width_scaled(&armor_txt, 0.88)
            + draw.styled_text_width_scaled(&food_txt, 0.88)
            + 26.0;
        let row4_w = draw.styled_text_width_scaled(&held_short, 0.88)
            + draw.styled_text_width_scaled(&cd_txt, 0.88)
            + 26.0;

        let card_w = (row1_w.max(row3_w).max(row4_w) * card_scale).clamp(146.0, 224.0);
        let card_h = 54.0_f32;
        let tx = (sx - card_w * 0.5).clamp(4.0, (sw - card_w - 4.0).max(4.0));
        let ty = (sy - card_h - 6.0).clamp(4.0, (sh - card_h - 4.0).max(4.0));

        // Floating 3D Prism Liquid Glass Card directly anchored above player's head!
        let accent2 = prism_secondary_accent(accent);
        draw_prism_liquid_panel(
            draw,
            tx,
            ty,
            card_w,
            card_h,
            8.0,
            theme.background,
            accent,
            accent2,
            prism_time,
            prism_intensity.max(0.65),
            0.94,
        );
        // Subtle downward anchor pointer triangle pointing at the player's head
        let mid_x = tx + card_w * 0.5;
        draw.quad(
            [
                [mid_x - 4.0, ty + card_h],
                [mid_x + 4.0, ty + card_h],
                [mid_x, ty + card_h + 4.5],
                [mid_x, ty + card_h + 4.5],
            ],
            with_alpha(accent, 0xCC),
        );

        // Row 1: Player Name + Distance
        draw.styled_text(&name, [tx + 8.0, ty + 4.5], 0xFFFF_FFFF, false);
        let dw = draw.styled_text_width_scaled(&dist_lbl, 0.88);
        draw.styled_text_scaled(
            &dist_lbl,
            [tx + card_w - dw - 8.0, ty + 5.0],
            accent,
            0.88,
            false,
        );

        // Row 2: Rounded Glowing HP Bar
        let bar_x = tx + 8.0;
        let bar_y = ty + 16.0;
        let bar_w = card_w - 16.0;
        let bar_h = 8.5;
        let hp_ratio = (hp / max_hp).clamp(0.0, 1.0);
        let hp_col = health_bar_color(hp_ratio);
        draw_rounded_rect(draw, bar_x, bar_y, bar_w, bar_h, 4.2, 0xA812_1929);
        if bar_w * hp_ratio > 2.0 {
            draw_rounded_rect_gradient(
                draw,
                bar_x,
                bar_y,
                bar_w * hp_ratio,
                bar_h,
                4.2,
                hp_col,
                with_alpha(hp_col, 0xCC),
            );
        }
        let htw = draw.styled_text_width_scaled(&hp_txt, 0.85);
        draw.styled_text_scaled(
            &hp_txt,
            [bar_x + (bar_w - htw) * 0.5, bar_y + 1.0],
            0xFFFF_FFFF,
            0.85,
            false,
        );

        // Row 3: Armor & Hunger mini badges
        let r3_y = ty + 27.5;
        draw_rounded_rect(draw, tx + 8.0, r3_y, (bar_w - 4.0) * 0.5, 11.0, 4.0, 0x7014_2238);
        draw.styled_text_scaled(&armor_txt, [tx + 12.0, r3_y + 2.0], 0xFF38_BDF8, 0.86, false);

        let food_x = tx + 8.0 + (bar_w - 4.0) * 0.5 + 4.0;
        draw_rounded_rect(draw, food_x, r3_y, (bar_w - 4.0) * 0.5, 11.0, 4.0, 0x702B_1D12);
        draw.styled_text_scaled(&food_txt, [food_x + 4.0, r3_y + 2.0], 0xFFF5_9E0B, 0.86, false);

        // Row 4: Held Item + Live Attack Cooldown Bar & Remaining Time
        let r4_y = ty + 41.0;
        draw.styled_text_scaled(&held_short, [tx + 8.0, r4_y], 0xFFE2_E8F0, 0.86, false);
        let cd_w = draw.styled_text_width_scaled(&cd_txt, 0.86);
        let cd_col = if rem_cd <= 0.02 { 0xFF10_B981 } else { 0xFFF5_9E0B };
        draw.styled_text_scaled(
            &cd_txt,
            [tx + card_w - cd_w - 8.0, r4_y],
            cd_col,
            0.86,
            false,
        );
        // Micro attack cooldown progress strip along very bottom of card
        draw_rounded_rect(draw, tx + 8.0, ty + card_h - 3.0, bar_w, 2.0, 1.0, 0x440A_0E1A);
        if bar_w * cd_scale > 1.5 {
            draw_rounded_rect_gradient(
                draw,
                tx + 8.0,
                ty + card_h - 3.0,
                bar_w * cd_scale,
                2.0,
                1.0,
                cd_col,
                accent,
            );
        }
    }
}

fn draw_waypoint_labels(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    state: &DytonState,
    sw: f32,
    sh: f32,
    cam: Option<&mod_api::Camera>,
) {
    let cam_pos = cam.map(|c| c.position).unwrap_or([0.0; 3]);
    for (name, pos, color) in &state.waypoints {
        if !is_finite_vec3(*pos) {
            continue;
        }
        let anchor = [pos[0], pos[1] + 1.4, pos[2]];
        let Some(ndc) = host.project(anchor) else {
            continue;
        };
        if !is_ndc_visible(ndc) {
            continue;
        }
        let Some([sx, sy]) = ndc_to_screen(ndc, sw, sh) else {
            continue;
        };
        let dist = dist_sq_3d(*pos, cam_pos).sqrt();
        let label = format!("★ {name} [{dist:.0}m]");
        let w = draw.styled_text_width(&label) + 10.0;
        let tx = (sx - w * 0.5).clamp(2.0, (sw - w - 2.0).max(2.0));
        let ty = (sy - 14.0).clamp(2.0, (sh - 16.0).max(2.0));
        let col = with_alpha(*color, 0xFF);
        draw.fill([tx, ty, w, 13.0], 0xCC0D_1117);
        draw.fill([tx, ty, 2.0, 13.0], col);
        draw.styled_text(&label, [tx + 5.0, ty + 2.5], col, true);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_armor_hud(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    sw: f32,
    sh: f32,
    theme: ThemePalette,
    prism_time: f32,
    prism_intensity: f32,
) {
    let Some(lp) = host.local_player() else { return };
    let Some(liv) = host.living(lp.entity()) else { return };
    let slots = [
        ("K", EquipmentSlot::Head),
        ("G", EquipmentSlot::Chest),
        ("P", EquipmentSlot::Legs),
        ("B", EquipmentSlot::Feet),
    ];
    let mut equipped = 0usize;
    let mut labels: Vec<&str> = Vec::with_capacity(4);
    for (short, slot) in slots {
        if liv.equipment(host, slot).is_some() {
            equipped += 1;
            labels.push(short);
        }
    }
    if equipped == 0 {
        return;
    }
    let txt = format!("Zırh [{equipped}/4]: {}", labels.join(" "));
    let w = draw.styled_text_width(&txt) + 14.0;
    let x = (sw * 0.5 - w * 0.5).max(8.0);
    let y = (sh - 58.0).max(24.0);
    draw_hud_card(
        draw,
        x,
        y,
        w,
        15.0,
        theme,
        false,
        prism_time + 0.4,
        prism_intensity,
    );
    draw.styled_text(&txt, [x + 7.0, y + 3.5], theme.accent, true);
}

fn draw_crosshair_plus(
    draw: &mut dyn DrawContext,
    cx: f32,
    cy: f32,
    bps_speed: f64,
    theme: ThemePalette,
) {
    // Dynamic spread expands subtly while sprinting/moving fast
    let gap = 3.0 + (bps_speed as f32 * 0.35).clamp(0.0, 5.0);
    let arm = 5.5_f32;
    let thick = 1.5_f32;
    let outline = 0xCC00_0000;

    // Top, Bottom, Left, Right arms with crisp dark outline
    let rects = [
        [cx - thick * 0.5, cy - gap - arm, thick, arm],
        [cx - thick * 0.5, cy + gap, thick, arm],
        [cx - gap - arm, cy - thick * 0.5, arm, thick],
        [cx + gap, cy - thick * 0.5, arm, thick],
    ];
    for [rx, ry, rw, rh] in rects {
        draw.fill([rx - 0.75, ry - 0.75, rw + 1.5, rh + 1.5], outline);
        draw.fill([rx, ry, rw, rh], theme.accent);
    }
    // Center dot
    draw.fill([cx - 1.0, cy - 1.0, 2.0, 2.0], 0xFFFF_FFFF);
}

fn draw_hit_marker(draw: &mut dyn DrawContext, cx: f32, cy: f32, alpha_t: f32) {
    let alpha = (alpha_t * 255.0).round().clamp(0.0, 255.0) as u8;
    if alpha < 8 {
        return;
    }
    let color = with_alpha(0xFFFF_3B5C, alpha);
    let inner = 3.5_f32;
    let outer = 9.5_f32;
    let t = 1.1_f32;

    // 4 diagonal arms forming a crisp X using DrawContext::quad
    let dirs: [(f32, f32); 4] = [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)];
    for (sx, sy) in dirs {
        let p0 = [cx + sx * inner, cy + sy * inner];
        let p1 = [cx + sx * outer, cy + sy * outer];
        // Perpendicular thickness offset
        let nx = -sy * t;
        let ny = sx * t;
        let corners = [
            [p0[0] - nx, p0[1] - ny],
            [p1[0] - nx, p1[1] - ny],
            [p1[0] + nx, p1[1] + ny],
            [p0[0] + nx, p0[1] + ny],
        ];
        draw.quad(corners, color);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_notifications(
    draw: &mut dyn DrawContext,
    state: &DytonState,
    sw: f32,
    sh: f32,
    now_ms: u64,
    theme: ThemePalette,
    prism_time: f32,
    prism_intensity: f32,
) {
    let mut y = (sh - 28.0).max(40.0);
    let toast_h = 21.0_f32;
    let accent2 = prism_secondary_accent(theme.accent);

    for (idx, (msg, created_ms)) in state.notifications.iter().rev().enumerate() {
        let age = now_ms.saturating_sub(*created_ms);
        if age >= NOTIFICATION_TTL_MS {
            continue;
        }
        let fade = notification_alpha(age, NOTIFICATION_TTL_MS);
        let progress = 1.0 - (age as f32 / NOTIFICATION_TTL_MS as f32).clamp(0.0, 1.0);

        let tw = draw.styled_text_width(msg) + 22.0;
        let w = tw.max(124.0).min(sw * 0.45);
        // Subtle slide-in offset on the first 180ms
        let slide = if age < 180 {
            (1.0 - age as f32 / 180.0) * 18.0
        } else {
            0.0
        };
        let x = (sw - w - 10.0 + slide).max(8.0);

        let bg_alpha = (210.0 * fade) as u8;
        let accent_alpha = (255.0 * fade) as u8;
        let text_alpha = (255.0 * fade) as u8;
        if text_alpha < 8 {
            continue;
        }

        if prism_intensity > 0.02 {
            draw_prism_liquid_panel(
                draw,
                x,
                y,
                w,
                toast_h,
                7.5,
                theme.background,
                theme.accent,
                accent2,
                prism_time + idx as f32 * 0.22,
                prism_intensity,
                fade,
            );
            draw_rounded_rect_gradient(
                draw,
                x + 2.5,
                y + 3.5,
                2.5,
                toast_h - 7.0,
                1.25,
                with_alpha(theme.accent, accent_alpha),
                with_alpha(accent2, accent_alpha),
            );
            let prog_w = ((w - 12.0) * progress).max(0.0);
            if prog_w > 2.0 {
                draw_rounded_rect_gradient(
                    draw,
                    x + 6.0,
                    y + toast_h - 2.6,
                    prog_w,
                    1.8,
                    0.9,
                    with_alpha(theme.accent, accent_alpha),
                    with_alpha(accent2, accent_alpha),
                );
            }
        } else {
            draw.fill_gradient(
                [x, y, w, toast_h],
                with_alpha(theme.panel, bg_alpha),
                with_alpha(theme.background, bg_alpha),
            );
            draw.fill([x, y, 2.5, toast_h], with_alpha(theme.accent, accent_alpha));
            draw.fill(
                [x + 2.5, y + toast_h - 1.5, (w - 2.5) * progress, 1.5],
                with_alpha(theme.accent, accent_alpha),
            );
        }
        draw.styled_text(msg, [x + 9.0, y + 5.5], with_alpha(theme.text, text_alpha), true);

        y -= toast_h + 5.0;
        if y < 60.0 {
            break;
        }
    }
}

// ============================================================================
// Pure color / projection / math utilities (unit-tested)
// ============================================================================

/// Returns true if an NDC coordinate `[nx, ny, rev_z]` from `ClientHost::project`
/// is in front of the camera and within safe screen bounds (prevents behind-camera mirroring).
#[inline]
pub fn is_ndc_visible(ndc: [f32; 3]) -> bool {
    let [nx, ny, nz] = ndc;
    nx.is_finite()
        && ny.is_finite()
        && nz.is_finite()
        && nz > 0.0
        && (-1.15..=1.15).contains(&nx)
        && (-1.15..=1.15).contains(&ny)
}

/// Computes smooth fade-in / fade-out alpha `[0.0, 1.0]` for toast notifications.
pub fn notification_alpha(age_ms: u64, ttl_ms: u64) -> f32 {
    if age_ms >= ttl_ms || ttl_ms == 0 {
        return 0.0;
    }
    let fade_in = 180.0_f32;
    let fade_out = 600.0_f32;
    let remain = (ttl_ms - age_ms) as f32;
    if (age_ms as f32) < fade_in {
        (age_ms as f32 / fade_in).clamp(0.0, 1.0)
    } else if remain < fade_out {
        (remain / fade_out).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

#[inline]
fn with_alpha(argb: u32, alpha: u8) -> u32 {
    ((alpha as u32) << 24) | (argb & 0x00FF_FFFF)
}

#[inline]
fn argb_to_rgb_f32(argb: u32) -> [f32; 3] {
    let r = (((argb >> 16) & 0xFF) as f32 / 255.0).clamp(0.0, 1.0);
    let g = (((argb >> 8) & 0xFF) as f32 / 255.0).clamp(0.0, 1.0);
    let b = ((argb & 0xFF) as f32 / 255.0).clamp(0.0, 1.0);
    [r, g, b]
}

fn health_bar_color(ratio: f32) -> u32 {
    if ratio > 0.6 {
        0xFF10_B981 // Emerald
    } else if ratio > 0.3 {
        0xFFF5_9E0B // Amber
    } else {
        0xFFFF_3B5C // Crimson
    }
}

fn shift_accent_brightness(argb: u32, row_idx: usize) -> u32 {
    let wave = ((row_idx as f32 * 0.45).sin() * 0.14) + 0.93;
    let r = (((argb >> 16) & 0xFF) as f32 * wave).clamp(0.0, 255.0) as u32;
    let g = (((argb >> 8) & 0xFF) as f32 * wave).clamp(0.0, 255.0) as u32;
    let b = ((argb & 0xFF) as f32 * wave).clamp(0.0, 255.0) as u32;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{Camera, FogData, WorldDrawUsage, WorldRenderView};

    #[derive(Default)]
    struct MockWorldDraw {
        lines: Vec<WorldLine>,
        quads: Vec<WorldQuad>,
        line_cap: u32,
        quad_cap: u32,
    }

    impl MockWorldDraw {
        fn with_cap(line_cap: u32, quad_cap: u32) -> Self {
            Self {
                lines: Vec::new(),
                quads: Vec::new(),
                line_cap,
                quad_cap,
            }
        }
    }

    impl WorldDrawContext for MockWorldDraw {
        fn lines(&mut self, lines: &[WorldLine]) -> Result<(), mod_api::DrawError> {
            self.lines.extend_from_slice(lines);
            Ok(())
        }
        fn quads(&mut self, quads: &[WorldQuad]) -> Result<(), mod_api::DrawError> {
            self.quads.extend_from_slice(quads);
            Ok(())
        }
        fn usage(&self) -> WorldDrawUsage {
            WorldDrawUsage {
                lines: self.lines.len() as u32,
                line_capacity: self.line_cap,
                quads: self.quads.len() as u32,
                quad_capacity: self.quad_cap,
                instances_used: 0,
                instances_capacity: 128,
            }
        }
    }

    #[derive(Default)]
    struct MockDraw {
        fills: Vec<([f32; 4], u32)>,
        gradients: Vec<([f32; 4], u32, u32)>,
        quads: Vec<([[f32; 2]; 4], u32)>,
        texts: Vec<(String, [f32; 2], u32)>,
    }

    impl DrawContext for MockDraw {
        fn fill(&mut self, rect: [f32; 4], argb: u32) {
            self.fills.push((rect, argb));
        }
        fn fill_gradient(&mut self, rect: [f32; 4], top: u32, bottom: u32) {
            self.gradients.push((rect, top, bottom));
        }
        fn quad(&mut self, corners: [[f32; 2]; 4], argb: u32) {
            self.quads.push((corners, argb));
        }
        fn text(&mut self, text: &str, at: [f32; 2], argb: u32, _shadow: bool) {
            self.texts.push((text.to_string(), at, argb));
        }
        fn text_width(&self, text: &str) -> f32 {
            text.chars().count() as f32 * 6.0
        }
        fn size(&self) -> [f32; 2] {
            [1280.0, 720.0]
        }
    }

    struct MockClientHost {
        now_ms: u64,
        cam: Camera,
        hit: Option<mod_api::Hit>,
    }

    impl Host for MockClientHost {}
    impl ClientHost for MockClientHost {
        fn millis(&self) -> u64 {
            self.now_ms
        }
        fn playing(&self) -> bool {
            true
        }
        fn camera(&self) -> Option<Camera> {
            Some(self.cam.clone())
        }
        fn raycast(&self, _distance: f32) -> Option<mod_api::Hit> {
            self.hit
        }
    }

    #[test]
    fn test_tracer_origin_is_in_front_of_camera() {
        let cam = [10.0, 65.0, 20.0];
        let origin = tracer_origin(cam, 0.0, 0.0);
        // Facing +Z (yaw 0, pitch 0): origin must be +0.35 blocks along +Z, never exact cam_pos
        assert!((origin[0] - 10.0).abs() < 1e-6);
        assert!(origin[2] > cam[2] + 0.30);
        assert!(dist_sq_3d(cam, origin) > 0.1);
    }

    #[test]
    fn test_ndc_visibility_filters_behind_camera() {
        assert!(!is_ndc_visible([0.0, 0.0, -0.5]));
        assert!(!is_ndc_visible([0.0, 0.0, 0.0]));
        assert!(!is_ndc_visible([2.5, 0.0, 0.5]));
        assert!(!is_ndc_visible([f32::NAN, 0.0, 0.5]));
        assert!(is_ndc_visible([0.0, 0.0, 0.42]));
        assert!(is_ndc_visible([-0.9, 0.9, 0.01]));
    }

    #[test]
    fn test_radar_rotation_forward_is_up() {
        // Facing South (+Z, yaw=0): an entity 24 blocks to +Z should appear UP (negative Y)
        let [rx, ry] = radar_project_offset(0.0, 24.0, 0.0, 48.0, 40.0);
        assert!(rx.abs() < 1e-3);
        assert!((ry - (-20.0)).abs() < 1e-3);

        // Entity 24 blocks to West (-X) while facing South (+Z) is to the RIGHT (+X)
        let [rx2, ry2] = radar_project_offset(-24.0, 0.0, 0.0, 48.0, 40.0);
        assert!((rx2 - 20.0).abs() < 1e-3);
        assert!(ry2.abs() < 1e-3);
    }

    #[test]
    fn test_entity_and_block_classification() {
        assert_eq!(
            classify_entity_str("minecraft:player", true),
            EntityKindGroup::Player
        );
        assert_eq!(
            classify_entity_str("minecraft:creeper", true),
            EntityKindGroup::Hostile
        );
        assert_eq!(
            classify_entity_str("minecraft:cow", true),
            EntityKindGroup::Passive
        );
        assert_eq!(
            classify_entity_str("StevePlayer99", true),
            EntityKindGroup::Player
        );

        let mut st = DytonState::new();
        st.set_enabled("ore_esp", true, 100);
        st.set_enabled("chest_esp", true, 100);
        st.set_enabled("end_portal_esp", true, 100);
        let flags = BlockScanFlags::from_state(&st);
        assert!(classify_esp_block("minecraft:diamond_ore", [1, 2, 3], &flags).is_some());
        assert!(classify_esp_block("minecraft:ender_chest", [1, 2, 3], &flags).is_some());
        assert!(classify_esp_block("minecraft:end_portal_frame", [1, 2, 3], &flags).is_some());
        assert!(classify_esp_block("minecraft:stone", [1, 2, 3], &flags).is_none());
    }

    #[test]
    fn test_3d_render_level_stage_draws_highlight_trails_waypoints_and_respects_budget() {
        let mut st = DytonState::new();
        st.set_enabled("block_highlight", true, 100);
        st.set_enabled("trails", true, 100);
        st.set_enabled("waypoints", true, 100);
        st.push_trail_point([0.0, 64.0, 0.0]);
        st.push_trail_point([1.0, 64.0, 0.0]);
        st.push_trail_point([2.0, 64.0, 0.0]);
        st.add_waypoint("Ev".to_string(), [10.0, 64.0, 10.0], 0xFF00_F5D4);
        st.cached_esp_blocks.push(EspBlockEntry {
            pos: [5, 64, 5],
            color: 0xFF00_F5D4,
            filled: true,
            category: "ore",
        });

        let host = MockClientHost {
            now_ms: 1000,
            cam: Camera {
                position: [0.0, 65.6, 0.0],
                yaw: 0.0,
                pitch: 0.0,
                dimension: "minecraft:overworld".to_string(),
                ..Camera::default()
            },
            hit: Some(mod_api::Hit {
                block_x: 0,
                block_y: 64,
                block_z: 3,
                x: 0.5,
                y: 64.5,
                z: 3.0,
                block: mod_api::BlockKey(1),
            }),
        };

        let view = WorldRenderView {
            camera: [0.0, 65.6, 0.0],
            partial_tick: 0.5,
            game_time: 100,
        };
        let mut draw = MockWorldDraw::with_cap(512, 128);
        let mut ev = RenderLevelStageEvent {
            stage: RenderLevelStage::AfterLevel,
            view: &view,
            draw: &mut draw,
        };
        handle_render_level_stage(&host, &mut ev, &st);

        // 12 (highlight) + 12 (cached ore) + 4 (2 trail segments * 2 rails) + 16 (waypoint box+4 beam lines)
        assert!(draw.lines.len() >= 44, "Expected 3D ESP lines, got {}", draw.lines.len());
        assert!(draw.quads.len() >= 18, "Expected 3D quads, got {}", draw.quads.len());

        // Tiny capacity budget must never overflow
        let mut tiny_draw = MockWorldDraw::with_cap(12, 6);
        let mut tiny_ev = RenderLevelStageEvent {
            stage: RenderLevelStage::AfterLevel,
            view: &view,
            draw: &mut tiny_draw,
        };
        handle_render_level_stage(&host, &mut tiny_ev, &st);
        assert!(tiny_draw.lines.len() <= 12);
        assert!(tiny_draw.quads.len() <= 6);
    }

    #[test]
    fn test_2d_hud_draws_sorted_arraylist_coords_hitmarker_and_notifications() {
        let mut st = DytonState::new();
        st.current_fps = 144;
        st.bps_speed = 5.61;
        st.hit_marker_until_ms = 1200;
        st.set_enabled("crosshair_plus", true, 900);
        st.set_enabled("radar_hud", true, 900);
        st.push_notification("KillAura: AÇIK", 950);

        let host = MockClientHost {
            now_ms: 1000,
            cam: Camera {
                position: [80.0, 70.0, -160.0],
                yaw: 180.0,
                pitch: 0.0,
                dimension: "minecraft:overworld".to_string(),
                ..Camera::default()
            },
            hit: None,
        };
        // First verify custom Inter font + Prism Liquid Glass HUD panels emit batched spans & quads
        let mut draw_custom = MockDraw::default();
        let mut ev_custom = GuiRenderPostEvent {
            batch: &mut draw_custom,
            gui_hidden: false,
            focused: true,
        };
        handle_gui_render_post(&host, &mut ev_custom, &mut st);
        assert!(draw_custom.fills.len() > 200, "Custom Inter font should emit batched fill spans");
        assert!(
            draw_custom.quads.len() > 40,
            "Prism Liquid Glass HUD + hit marker should emit smooth rounded & caustic quads"
        );

        // Then verify classic HUD + vanilla font fallback emits exact HUD text strings & 4 hit-marker quads
        st.set_enabled("custom_font", false, 900);
        if let Some(m) = st.get_module_mut("click_gui") {
            if let Some(s) = m.settings.iter_mut().find(|s| s.key == "hud_prism_glass") {
                s.value = crate::state::SettingValue::Bool(false);
            }
        }
        let mut draw = MockDraw::default();
        let mut ev = GuiRenderPostEvent {
            batch: &mut draw,
            gui_hidden: false,
            focused: true,
        };
        handle_gui_render_post(&host, &mut ev, &mut st);

        assert!(draw.texts.iter().any(|(t, _, _)| t.contains("DYTON PRO+ v2.1") && t.contains("144 FPS")));
        assert!(draw.texts.iter().any(|(t, _, _)| t.contains("Nether: 10, -20") && t.contains("N (-Z)")));
        assert!(draw.texts.iter().any(|(t, _, _)| t.contains("KillAura: AÇIK")));
        assert_eq!(draw.quads.len(), 4, "Hit marker X should submit 4 diagonal quads in classic HUD mode");
    }

    #[test]
    fn test_fov_fog_and_submersion_hooks() {
        let mut st = DytonState::new();
        st.set_enabled("fov_modifier", true, 100);
        st.set_enabled("world_theme", true, 100);
        st.set_enabled("no_weather", true, 100);

        let host = MockClientHost {
            now_ms: 100,
            cam: Camera::default(),
            hit: None,
        };

        let mut fov_ev = ComputeFovEvent {
            partial: 0.5,
            camera: [0.0; 3],
            degrees: 70.0,
        };
        handle_compute_fov(&host, &mut fov_ev, &st);
        assert!((fov_ev.degrees - 80.5).abs() < 0.05);

        let mut rgb = [0.5, 0.5, 0.5];
        let mut fog_col_ev = ComputeFogColorEvent {
            partial: 0.5,
            camera: [0.0; 3],
            fog_type: FogType::Atmospheric,
            rgb: &mut rgb,
        };
        handle_compute_fog_color(&host, &mut fog_col_ev, &st);
        assert!(rgb[1] > 0.9 && rgb[2] > 0.8);

        let mut fog_data = FogData {
            color: [0.2, 0.2, 0.2, 1.0],
            environmental_start: 10.0,
            environmental_end: 40.0,
            render_distance_start: 64.0,
            render_distance_end: 128.0,
            sky_end: 128.0,
            cloud_end: 128.0,
        };
        let mut rf_ev = RenderFogEvent {
            partial: 0.5,
            camera: [0.0; 3],
            fog_type: FogType::Water,
            fog: &mut fog_data,
        };
        handle_render_fog(&host, &mut rf_ev, &st);
        assert!(fog_data.environmental_start >= 512.0);
        assert!(fog_data.render_distance_end >= 1024.0);

        let mut sub_type = FogType::Lava;
        let mut sub_ev = CameraSubmersionEvent {
            camera: [0.0; 3],
            fog_type: &mut sub_type,
        };
        handle_camera_submersion(&host, &mut sub_ev, &st);
        assert_eq!(sub_type, FogType::Atmospheric);
    }

    #[test]
    fn test_rolling_shell_scanner_bijection_and_long_range_radius() {
        use std::collections::HashSet;

        // Verify exact 1-to-1 coverage of [-rx..=rx] x [-ry..=ry] x [-rx..=rx] \ {[0,0,0]}
        let rx = 6_i32;
        let ry = 3_i32;
        let mut seen = HashSet::new();
        for shell in 1..=rx {
            let count = shell_point_count(shell, ry);
            for i in 0..count {
                let p = shell_point_at(shell, ry, i);
                assert!(
                    p[0].abs() <= shell && p[2].abs() <= shell && p[1].abs() <= ry.min(shell),
                    "out-of-bounds shell point {p:?} on shell={shell} ry={ry}"
                );
                assert_eq!(
                    p[0].abs().max(p[1].abs()).max(p[2].abs()),
                    shell,
                    "point {p:?} not on Chebyshev shell {shell}"
                );
                assert!(seen.insert(p), "duplicate shell point {p:?}");
            }
        }
        let expected_total = ((2 * rx + 1) * (2 * ry + 1) * (2 * rx + 1) - 1) as usize;
        assert_eq!(seen.len(), expected_total);

        // Verify Chest ESP default radius reaches 48 blocks (not stuck at 5 blocks!)
        let mut st = DytonState::new();
        st.set_enabled("chest_esp", true, 100);
        let flags = BlockScanFlags::from_state(&st);
        assert!(flags.chest_esp && flags.max_radius >= 48);
    }
}

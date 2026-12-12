        # DYTON PRO+ — Sıfırdan Kurulum Promptu

    **v2.1** · Dil: Türkçe · Hedef: Minecraft Java Edition · Platform: Linux / Windows / macOS

    Repo kökünde **`plan.md`** oluştur (aşağıdaki PLAN ÇIKTISI bölümü = planın iskeleti). **TODO.md / task listesi yok.**
    Her adım bitince `plan.md`'deki `- [ ]` işaretini `- [x]` yap. Her faz sonunda `./qa.sh` çalıştır, çıktıyı `plan.md`'ye yapıştır. Kapı kırmızıysa dur, düzelt, yeşile çevir.

    **Dil:** Yanıtlar, `plan.md`, kod yorumları, UI metinleri, log'lar → Türkçe. Sınıf/metot/alan adları, protokol anahtarları, paket adları → İngilizce.

    ---

    ## 1. YÖNETİŞİM (NON-NEGOTIABLE)

    1. **Tek doğruluk kaynağı `plan.md`.** TODO.md, TASKS.md, checklist.md yaratma.
    2. **Hiçbir dosya eksik yazılmaz.** `// TODO`, boş gövdeli metot, `UnsupportedOperationException` yasak. Sınıf ya tam çalışır ya hiç yazılmaz.
    3. **Kod modu zorunlu.** `execute` içinde toplu/paralel tool çağrıları kullan; dosyaları tek tek aç-kapatma. Yazmalar toplu.
    4. **Dev dosya yasak.** Sınıf ≤ 400 satır (300'ü aşarsa parçalanır). Modül alt sınıfları tek dosyada toplanmaz.
    5. **Sürüm-özel kod ayrı source set.** Ortak kod (`src/main/java`) **asla** tek bir Minecraft sürümünün API'sine göre yazılmaz. Ortak katman yalnız şu arayüzlere bağlıdır: `GameVersion`, `CompatFeature`, `RenderBridge`, `PacketBridge`, `EntityBridge`, `WorldBridge`, `InputBridge`, `ItemBridge`, `InventoryBridge`, `ScoreboardBridge`.
    6. **Her modül registry'de.** `ModuleRegistry` dışında kalan modül sınıfı = derleme hatası.
    7. **Oyun asla çökmez.** Native/kernel/AI/ağ hataları `ErrorReporter` ile yutulur. Oyun thread'i asla bloklanmaz (ağ: async + timeout).
    8. **Her native çağrı `tryXxx()` sarmalayıcısından geçer.** `UnsatisfiedLinkError` bir `Error`'dır, açıkça yakalanır; kütüphane yoksa özellik devre dışı kalır, oyun devam eder.
    9. **Yorum sadece anlaşılmayanı açıklar.** Tekrar cümle, boş yorum, "magic" yasak.
    10. **Derleme:** Java 25 (26.3 profili) / Java 21 (1.21.5 profili), `-Xlint:all -Werror`, UTF-8, 4 boşluk.
    11. **Gizli değerler config'e düz metin yazılmaz.** API anahtarı/token OS keystore'da veya şifreli dosyada.
    12. **Özellik eksik bırakılmaz.** "Yapılacak" yerine çalışan kod + kabul kriteri testi.

    ---

    ## 2. DOĞRULANMIŞ SÜRÜM GERÇEKLERİ

    | Sürüm | Rol | Mappings | Fabric API | Loader | Java | Gradle | Loom |
    |---|---|---|---|---|---|---|---|
    | **26.3** "Wilderness Bound" | **BİRİNCİL** | Mojang resmi (Yarn 26.x **yok**) | `0.164.1+26.3` | `0.20.1` | **25** | 9.4.0 | `net.fabricmc.fabric-loom` 1.15 (remapsiz) |
    | 26.2 | İkincil | Mojang resmi | — | 0.20.x | 25 | 9.4.0 | aynı |
    | 26.1 "Tiny Takeover" | İkincil | Mojang resmi (ilk obfuscate'siz) | — | 0.18.6 | 25 | 9.4.0 | aynı |
    | **1.21.5** | **İKİNCİL (legacy hat)** | Yarn `1.21.5+build.1` | `0.126.0+1.21.5` | `0.16.9` | 21 | 8.10.2 | eski `fabric-loom` (remap'li) |
    | 1.21.11 | legacy referans | Yarn | — | — | 21 | 8.10.2 | eski |

    **26.x kuralları:**
    - 26.1 ilk obfuscate'siz sürüm → 1.21.11 ve öncesi modlar recompile olmadan çalışmaz. **Yarn 26.x'te desteklenmiyor → Mojang mappings zorunlu.**
    - **Remapsiz Loom:** `net.fabricmc.fabric-loom` (eski `fabric-loom`/`fabric-loom-remap` kullanılmaz). `modImplementation`/`modCompileOnly` → `implementation`/`compileOnly`. `remapJar` → `jar`.
    - `fabric.mod.json` `depends` → **`fabric-api`** (`fabric` mod id'si kaldırıldı).
    - `HudRenderCallback` **kaldırıldı** → `HudElementRegistry`.
    - Fabric API yeniden adlandırmaları (`ItemGroupEvents` → `CreativeModeTabEvents` vb.) — kullanmadan önce API'yi doğrula.
    - **26.2'den itibaren OpenGL/Vulkan backend seçilebilir** (Vulkan deneysel), OpenGL ileride kaldırılacak → **render katmanı backend-agnostic olmalı.**

    **Referans mod durumları (26.3):**
    - **Sodium `0.9.3-beta.5`** (26.3) / `0.9.2` stabil → referans **Sodium**. Embeddium'un son build'i 1.21.4 (Oca 2025) → **26.x desteklemiyor.**
    - **Iris 26.3 ile uyumlu değil** → shader desteği "best-effort / OpenGL-only", Vulkan'da devre dışı + kullanıcı bildirimi.
    - **ViaFabricPlus `5.1.3`** (26.3, branch `ver/26.3`) → Fabric-only, client-only, 1.0.0→26.3.
    - 26.3: protocol `777`, data `5023`, resource pack `97.1`, data pack `121.0`.

    **Kaynaklar:** minecraft.wiki version sayfaları, fabricmc.net duyuruları, CaffeineMC/sodium release tag'leri, ViaVersion/ViaFabricPlus releases. `docs/VERSION-MATRIX.md` içinde URL'leriyle sabitlenir.

    ---

    ## 3. MİMARİ

    ```
    OYUN (JVM)
      module/combat  module/movement  module/player  module/render
      module/world   module/accounts  module/ai      module/optimize  module/bypass  module/misc
      ─────────────────────────────────────────────────────────────────────────
      ui/ (screen, theme, widget) · config/ · i18n/ · event/ · security/ · ai/ · util/
      ─────────────────────────────────────────────────────────────────────────
      core/  ModuleManager · ModuleRegistry · EventBus · ConfigManager · ConfigSchema · Keybinds · ErrorReporter
      ─────────────────────────────────────────────────────────────────────────
      compat/  GameVersion · CompatFeature · Render/Packet/Entity/World/Input/Item/Inventory/Scoreboard Bridge
      ─────────────────────────────────────────────────────────────────────────
      src/<sürüm>/  Profile + sürüm-özel mixin'ler
      ═══════════════════════════════════════════════════════════════════════
      NATIVE  dyton.so / dyton.dll / dyton.dylib        KERNEL  /dev/dyton (opsiyonel)
    ```

    - `module/*` paketleri Minecraft sınıflarına **doğrudan dokunmaz**; her şey `compat` köprüsünden geçer.
    - `native` ve `kernel` **opsiyonel**: kapalıyken oyun ve modun geri kalanı tam çalışır.
    - `ai` katmanı giriş/çıktı sınırlı: config okuma/yazma, mod aç/kapa, ayar değiştir. **Shell ve keyfi dosya erişimi yok.**

    ---

    ## 4. REPO YAPISI (100–200 klasör)

    ```
    dyton-pro-plus/
    ├── plan.md · README.md · LICENSE · settings.gradle · build.gradle · gradle.properties
    ├── .editorconfig · .gitignore
    ├── .github/workflows/ (build, ci, native, obfuscate, release, nightly)
    ├── gradle/wrapper/
    ├── buildSrc/src/main/kotlin/dev/dyton/gradle/
    ├── docs/ (ARCHITECTURE, MODULES, VERSION-MATRIX, NATIVE, KERNEL, SECURITY, THEMES, AI, ACCOUNTS, CONFIG, BUILD, OBFUSCATION, QA, CHANGELOG)
    ├── tools/
    │   ├── scripts/ (build-all, build-profile, package, clean, verify, dev-run, smoke, stage, sign, release-notes)
    │   ├── qa/ (module-registry-parity, mixin-audit, api-surface, i18n-coverage, config-schema, structure-check, perf-smoke)
    │   ├── obfuscator/ (pipeline, name-mangler, string-crypter, control-flow, constant-pool, watermark, anti-tamper, cli, config, tests)
    │   └── native/ (cmake-presets, cross-compile, strip, sign, symbol-map)
    ├── native/
    │   ├── common/src/ (loader, injector, hwid, memory, process, net, crypto, logging)
    │   ├── linux/src/ (main, preload, injector, ipc)
    │   ├── windows/src/ (main, dllmain, injector, attach)
    │   ├── macos/src/ (main, dylib, injector, mach_inject)
    │   ├── include/ (dyton_common.h, dyton_jni.h, dyton_protocol.h)
    │   └── cmake/
    ├── kernel/
    │   ├── src/ (main, syscall, memory, region, protect, ipc, proc)
    │   ├── include/ (uapi, internal)
    │   ├── user/ (client.c, cli.c, ipc.c)
    │   ├── windows/ (driver.c, dispatch.c, ioctl.c, inf, sign)   ← WDK, opsiyonel
    │   └── macos/ (kext.c, ioctl.c, plist, sign)                ← kext, opsiyonel
    ├── src/main/java/dev/dyton/pro/
    │   ├── core/ (Dyton, ModuleManager, ModuleRegistry, EventBus, ConfigManager, KeybindManager,
    │   │          NotificationManager, ErrorReporter, VersionInfo, DytonLogger, Scheduler, ServiceLoader)
    │   ├── event/ (Event, Cancelable, EventBusCore + events: Tick, Render, Packet, Chat, Key, Move, World,
    │   │           Damage, Attack, Entity, Screen, Hud, TickRate)
    │   ├── compat/ (GameVersion, CompatFeature, RenderBridge, PacketBridge, EntityBridge, WorldBridge,
    │   │            InputBridge, ItemBridge, InventoryBridge, ScoreboardBridge, MathUtil)
    │   ├── mixin/ (player, entity, world, client, gui, network, misc)
    │   ├── module/
    │   │   ├── combat/ (AimAssist, ArrowAssist, Aimbot, SilentAim, KillAura, Reach, AutoCrystal, Criticals,
    │   │   │            AutoArmor, AutoTotem, AutoRespawn, BedAura, KillEffect, AutoTool, AutoBlock)
    │   │   ├── movement/ (AutoBuild, Scaffold, Nuker, Freecam, Fly, Speed, Sprint, SafeWalk, NoFall, Step,
    │   │   │              AutoWalk, BoatSteer, SprintToggle)
    │   │   ├── player/ (SkinCopy, SkinDownloader, Chams, PlayerESP, ChestESP, BlockESP, EndPortalESP, OreESP,
    │   │   │             XRay, Nametags, Animation, SwingAnimation, WalkAnimation, HandChams)
    │   │   ├── render/ (Crosshair, HitMarker, HUD, ClickGUI, Notifications, WorldRenderer, SkyRenderer, Trails,
    │   │   │             ESPOverlay, BlockHighlight, Camera, Fullbright, NoWeather, FovModifier, Logo)
    │   │   ├── world/ (CustomSky, WorldTheme, TimeCycle, WeatherControl, MobControl, SpawnerControl,
    │   │   │            AutoBuildTemplate, ChestLoot, Waypoints, StructureESP, SeedRandom, ServerInfo)
    │   │   ├── misc/ (HUDLock, EasterEgg, AntiAFK, Discord, Streamer, Macro, Timer, ServerInfo, PlayerTracker,
    │   │   │           KillFeed, AutoGG, DebugOverlay)
    │   │   ├── optimize/ (ChunkOptimizer, EntityCulling, FogOptimizer, RenderDistance, AsyncChunk, MemoryOptimizer,
    │   │   │               ShaderCompat, TextureAtlas, CullFix, GpuProfile, SodiumExtra, FramePacer)
    │   │   ├── accounts/ (AccountManager, MicrosoftAuth, SrpSpoof, AccountGenerator, AccountStore, ProfileSwitcher,
    │   │   │               SkinFetcher, RandomName, MultiInstance)
    │   │   ├── ai/ (AiProvider, AiChat, AiConfigBuilder, AiWorkspace, AiLiveEditor, AiSettings, AiRateLimit,
    │   │   │         AiPromptTemplates, AiLocalModel)
    │   │   └── bypass/ (SpeedBypass, PositionBypass, RotationBypass, TimingBypass, HypixelProfile,
    │   │                 DonutSmpProfile, AnarchyProfile, TwoB2TProfile, ServerFingerprint)
    │   ├── ui/ (ScreenManager, Navigation, Panel, ScrollView, Tooltip, Toast, TextField, Slider, Toggle, ComboBox,
    │   │        ColorPicker, Button, Modal, NotificationList)
    │   │   ├── theme/ (ThemeManager, ThemeRegistry, BuiltinThemes, CustomTheme, ThemeCreator, ThemeEditor,
    │   │   │            BackgroundManager, ColorPalette, FontManager)
    │   │   ├── widget/ (LogoWidget, ModuleListWidget, InfoWidget, PingWidget, CPSWidget, CoordWidget, SessionWidget,
    │   │   │             AiWidget, AccountWidget, ThemeWidget, ClockWidget, NotificationWidget)
    │   │   └── screen/ (ClickGui, Combat, Movement, Player, Render, World, Misc, Optimize, Accounts, Ai,
    │   │                 ThemeCreator, Settings, Translation, Skin)
    │   ├── config/ (DyConfig, ConfigSchema, ConfigParser, ConfigWriter, PresetManager, PresetRegistry,
    │   │             ConfigEncryptor, ConfigMigrator, ConfigWatcher)
    │   ├── i18n/ (TranslationManager, TranslationBundle, LocaleRegistry, LanguageSelector, MissingKeyTracker)
    │   ├── platform/ (Platform, PlatformDetector, OSUtils, PathResolver, ProcessInfo, Permissions, SysInfo)
    │   ├── security/ (HwidProvider, HwidLock, LicenseService, CloudSecurity, GoogleOAuth, TokenStore,
    │   │               KeystoreProvider, IntegrityCheck, AntiTamper)
    │   ├── ai/ (ApiClient, HttpTransport, PromptBuilder, ResponseParser, ToolRouter, Workspace, ConfigPatch,
    │   │        LiveApply, ProviderRegistry, Json)
    │   └── util/ (MathUtils, Timer, Reflection, ThreadPool, FileUtils, ImageUtils, SkeletonPose, RandomUtils,
    │             ChatUtil, NameUtils, TextUtils, HashUtils, JsonUtil)
    ├── src/main/resources/
    │   ├── fabric.mod.json · dyton.mixins.json
    │   ├── assets/dyton/ (lang: en_us, tr_tr, ru_ru, de_de, fr_fr, uk_ua · textures: logo, icon, widgets/,
    │   │                  crosshair/, backgrounds/, particles/, gui/ · sounds/)
    │   └── native/ (dyton.so, dyton.dll, dyton.dylib — CI'da gömülür)
    ├── src/1.21.5/java/dev/dyton/pro/compat/v1_21_5/ (+ resources/dyton.mixins.extra.json)
    ├── src/26.3/java/dev/dyton/pro/compat/v26_3/ (+ resources/dyton.mixins.extra.json)
    ├── tests/ (unit, integration, fixtures)
    ├── ci/ (pipelines, matrix, artifacts, release-notes, changelog)
    ├── scripts/ (build, build-all, package, clean, dev, smoke, qa, verify, stage, sign, release, publish)
    └── third_party/ (NOTICE, licenses/, patches/, vendored/)
    ```

    `tools/qa/structure-check` klasör sayısını raporlar; <100 veya >200 ise kırmızı.

    ---

    ## 5. MODÜL KATALOĞU

    Her modül: `id`, `ad`, `kategori`, `varsayılan`, `toggle tuşu`, `ayar listesi`, **kabul kriteri**. Kriteri olmayan modül yazılmaz.

    **COMBAT** — `aim_assist` (FOV, smooth, speed, target head/body, only-visible, max-dist, teams) → hedef seçilir, FOV dışı hedef seçilmez · `arrow_assist` (gülle açı telafisi, latency-comp) · `aimbot` (silent/normal, FOV, smooth, target-part, priority) → rotation gider, göz sabit · `silent_aim` → vuruş açısı hedefe kilitli, kamera yerinde · `kill_aura` (CPS, range, armor, weapon, teams, rotate-mode) → aralık dışına çıkınca durur · `reach` (değer, only-on-ground, only-attack) · `auto_crystal` (bedrock, place/break delay, face, yaw-pitch) · `criticals` (onGround/package, delay) · `auto_armor` · `auto_totem` (slot, swap delay, threshold) · `auto_respawn` · `bed_aura` (range, place/break) · `kill_effect` (**ruh bedenden ayrılır**, particle tipi, süre, hız) → ölünce ruh animasyonu görünür · `auto_tool` · `auto_block`

    **MOVEMENT** — `auto_build` (**şablon dosyası yüklenir → otomatik inşa**, blok listesi, yön, hız, isabet düzeltme, ilerleme HUD'ı) · `scaffold` (place speed, rotation, tower, safe-walk) · `nuker` (radius, blok filtresi, mode) · `freecam` (detach, speed, fly, invert, waypoint) → kamera oyuncudan ayrılır, kontroller kilitlenir · `fly` (speed, vertical, glide, **XYZ pozisyon bypass**) · `speed` (mode, multiplier, **bypass profili**) → hızlanma server'a yansımasız · `sprint` · `safe_walk` · `no_fall` · `step` · `auto_walk` · `boat_steer` · `sprint_toggle`

    **PLAYER/GÖRÜNÜRLÜK** — `skin_copy` (başka oyuncunun skinini kopyala; `dy` komutu) · `skin_downloader` (tab listesinden **png/jpg/jpeg** skin indir) · `chams` · `player_esp` (isim/mesafe/kasa/hp) · `chest_esp` · `block_esp` · `end_portal_esp` · `ore_esp` (coal, iron, copper, gold, diamond, emerald, redstone, lapis) · `xray` (**ore'e özel değil**: tüm blok + entity + portal + piston görünürlüğü) · `nametags` · `swing_animation` · `walk_animation` · `hand_chams`

    **RENDER** — `crosshair` (**şekil** cross/dot/circle/triangle/custom, **boyut**, **kalınlık**, **gap**, **outline**, **sürekli dönme (spin speed)**, **RGB/Rainbow**, **hitmarker**, **yumuşak geçiş**) · `hit_marker` · `click_gui` (**RShift ile açılır**, sekmeli, arama, sürükle-bırak sıralama, modül toggle) · `logo` (**navbar logosu** = `dyton.png`, en-boy korunur, PNG/JPG/JPEG) · `hud` · `notifications` · `world_renderer` · `esp_overlay` · `block_highlight` · `sky_renderer` · `trails` · `camera` · `fullbright` · `no_weather` · `fov_modifier`

    **WORLD** — `custom_sky` (**Nebula mor/siyah, sarı, kara delik, nötron yıldızı** + custom) · `world_theme` (`dracula`, `mint`, `spring`, `purple_orbit`, `white`, `black`, `ice`, `blue_orbit`, `whale` → gökyüzü/sis/ışık/su paleti) · `time_cycle` · `weather_control` · `mob_control` · `spawner_control` · `auto_build_template` (şablon yönetimi) · `chest_loot` · `waypoints` · `structure_esp` · `seed_random` · `server_info`

    **OPTIMIZE** — `chunk_optimizer` (section yeniden kullanımı) · `entity_culling` · `fog_optimizer` · `render_distance_cap` · `async_chunk_build` · `memory_optimizer` (chunk cache) · `shader_compat` (**26.3'te Iris uyumsuz → OpenGL-only; Vulkan'da devre dışı + bildirim**) · `texture_atlas` · `cull_fix` · `gpu_profile` · `sodium_extra` (FPS/ping/hangı oda/overlay) · `frame_pacer`
    > Optimizer açıkken diğer modüller çalışmaya devam eder; iki renderer yarışmaz — tek sahiplik, `RenderBackend` seçimi.

    **ACCOUNTS** — `account_manager` (çoklu hesap, profil geçişi, otomatik sıralama) · `microsoft_auth` (**OAuth device-code**, kullanıcının kendi hesabı) · `srp_spoof` (offline/SRP uyumluluk katmanı) · `account_generator` (rastgele hesap üretici; **yalnız kendi offline test sunucunda**) · `account_store` · `profile_switcher` · `skin_fetcher` (Mojang skin API) · `random_name` · `multi_instance`

    **AI** — Sağlayıcılar: **Claude, ChatGPT, Gemini, DeepSeek, Qwen, Mistral, LM Studio, Ollama** (OpenAI-compatible endpoint ile hepsi).
    Tool API: `read_config`, `write_config`, `patch_config`, `list_modules`, `set_module_state`, `set_setting`, `search_settings`.
    Yazma **şema doğrulamalı + atomik + onay gerektiren** (onaysız kaydedilmez). **Yerel modeller (Ollama/LM Studio) aynı tool API'ye bağlanır → cloud gerekmez.** Stream, timeout, rate limit, sohbet geçmişi, prompt şablonları. **Shell/arbitrary dosya yok.**

    **BYPASS** — `SpeedBypass` · `PositionBypass` (XYZ düzeltmesi, fly için) · `RotationBypass` · `TimingBypass` · `ServerFingerprint` (sunucu tipi algılama) · profiller: `HypixelProfile`, `DonutSmpProfile`, `AnarchyProfile`, `TwoB2TProfile`.
    > "Çalışıyor" garantisi verilmez; sunucu tarafı değişince kırılabilir → modül durum raporu üretir.

    **PRESET'LER** — `legit` (görünmez, minimal) · `rage` (hepsi açık) · `middle` · `2b2t` · `anarchy` · `hypixel`. Yeni modül eklenince preset kapsam testi kırmızıya döner.

    **MISC** — `hud_lock` · `easter_egg` · `anti_afk` · `discord_rpc` · `streamer_mode` · `macro` · `timer` · `auto_gg` · `kill_feed` · `debug_overlay` · `player_tracker`

    **EASTER EGG** — `/dy konami` → gizli mod (overlay'ler kapanır) · `/dy logo|matrix|galaxy|su` → özel animasyon · ayarlarda **developer** sekmesi: `coffee`, `pigeon`, `42`, `teapot` · %1 ihtimalle ClickGUI açılışında 3 sn glitch (yalnız `legit`/`middle`, kapatılabilir)

    ---

    ## 6. KOMUTLAR

    `/dy` menü · `/dy copy <oyuncu>` skin kopyala · `/dy map <isim>` kayıtlı harita/config yükle · `/dy theme <isim>` · `/dy sky <preset>` · `/dy world <preset>` · `/dy ai <mesaj>` · `/dy accounts` · `/dy skin <oyuncu>` (png/jpg/jpeg indir) · `/dy config <preset>` · `/dy locale <tr|ru|en|de|fr>` · `/dy easter` · `/dy profile <hypixel|anarchy|2b2t|donut>`

    ---

    ## 7. YAPILANDIRMA

    **Birincil format `.dy`** (insan-okunur, yorum satırlı). `dyton.json` yalnız geriye dönük **read-only** ayna.

    ```
    # DYTON PRO+ yapılandırma
    module.combat.aim_assist = true
    module.combat.aim_assist.fov = 12.5
    module.combat.aim_assist.smooth = 0.75
    render.crosshair.shape = cross
    render.crosshair.spin_speed = 45.0
    render.crosshair.rgb = 1
    theme.ui = dracula
    locale = tr_TR
    ```

    - Tipler: `bool`, `int`, `long`, `double`, `float`, `string`, `color`, `path`, `keybind`, `enum`.
    - **`ConfigSchema` tek doğruluk kaynağı**: her modülün ayarı bir kez tanımlanır → UI otomatik üretilir, ayar kaybolmaz.
    - Atomik yazım (tmp → fsync → rename). Şifreli varyant `dyton.dyenc` (AES-GCM, PBKDF2) — gizlilik için, kimlik doğrulama için değil.
    - Konum: `<oyun>/config/dyton/`. Preset'ler `config/dyton/presets/`. `schema_version` ile otomatik migration.

    ---

    ## 8. TEMA

    **UI temaları (42)** — `dracula`, `mint`, `spring`, `purple_orbit`, `white`, `black`, `ice`, `blue_orbit`, `whale`, `zeus`, `turkish`, `cyberpunk`, `matrix`, `blood`, `sunset`, `gold`, `galaxy`, `emerald`, `abyss`, `neon_sunset`, `toxic_waste`, `void`, `crimson_night`, `amethyst`, `obsidian`, `solar_flare`, `arctic`, `cyberpunk_red`, `radioactive`, `supernova`, `midnight`, `inferno`, `matrix_green`, `ghost`, `plasma`, `holographic`, `starlight`, `deep_space`, `titanium`, `wolf`.
    > **`wolf` özel:** arka planda **şelale** (kurt emoji'si + akan su animasyonu).

    Tema alanları: `accent`, `accent_2`, `background`, `surface`, `text`, `text_muted`, `border`, `success`, `warning`, `danger`, `font`, `corner_radius`, `shadow`, `blur`, `animation_speed`.

    **Dünya temaları (9)** — `dracula`, `mint`, `spring`, `purple_orbit`, `white`, `black`, `ice`, `blue_orbit`, `whale`.

    **Custom Theme Creator — UI eksik olmaz.** Gerçek ekran: canlı önizleme, color picker, font seçimi, blur/shadow, gradient editörü, kaydetme. `CustomTheme` JSON → `themes/` → otomatik `ThemeRegistry` kaydı. Round-trip testi (kaydet→oku→aynı) geçmeli.

    **Özel arka plan** — kaynak `backgrounds/` veya kullanıcı seçimi. **İzinli formatlar:** `png`, `jpg`, `jpeg`, `tiff`, `ico`, `bmp`, `svg`, `ppm`, `gif`, `webp`. `ImageUtils` → `NativeImage` dönüşümü; desteklenmeyen format **sessizce yutulmaz**, hata bildirilir. `gif` animasyonlu (frame timer), `svg` rasterize edilir.

    ---

    ## 9. DİL / i18n

    `tr_TR` (varsayılan), `en_US`, `ru_RU`, `de_DE`, `fr_FR`, (+ `uk_UA`). `TranslationBundle` anahtar→metin. **Her dilde aynı anahtar kümesi** — eksik anahtar CI'da kırmızı. Tüm UI metinleri, tooltip'ler, bildirimler, komut açıklamaları çevrilir. Ayar *adları* İngilizce kalır, *açıklamaları* çevrilir.

    ---

    ## 10. NATIVE + KERNEL

    **Kütüphaneler:** Linux `dyton.so` · Windows `dyton.dll` · macOS `dyton.dylib`. Yükleme: `native/<dosya>` → jar içinden çıkar → `java.library.path`.

    **JNI ad eşleştirme:** Java paketindeki alt çizgi sembolde **çift alt çizgiye** dönüşür —
    `com.dyton.native_.NativeLoader.inject` → `Java_com_dyton_native__NativeLoader_inject`. Tümü `extern "C"`. **Kütüphane yoksa oyun düşmez.**

    **Injector (her platform):** Linux `dyton-inject` (LD_PRELOAD + dlopen) · Windows `dyton-inject.exe` (JVMTI Attach API) · macOS `dyton-inject` (DYLD_INSERT_LIBRARIES; SIP notu README'de).
    Tercih sırası: **1) Fabric mod yüklemesi** (yeterliyse) → 2) injector → 3) kernel (yalnız Linux, opsiyonel).

    **Kernel API (Linux, opsiyonel) — kontrat:**
    1. `getProtectedRegions()` boş dönebilir; o zaman `isKernelActive() == false` ve tüm kernel çağrıları **no-op**.
    2. Modül yüklüyse `/dev/dyton` açılır; `protectMemory(addr,len,flags)` **yalnız beyaz listedeki geçerli JVM heap bölgeleri** için çağrılır.
    3. **Geçersiz/sahte adres asla `SIGSEGV` üretmez** — canonical adres + kayıtlı bölge doğrulaması modülde yapılır.
    4. `onTick()` saniyede **bir kez** `protectMemory` çağırır, thread'i bloklamaz.
    5. **Kernel modülü derlenemezse build kırılmaz** — `make kernel` opsiyonel, CI'da ayrı job, başarısızlık **uyarı**.
    6. `/proc/dyton` → sürüm, bölge listesi, sayaçlar. CLI: `dyton-kernel-cli status|protect|regions`.
    7. Windows sürücüsü / macOS kext: aynı kontrat, imzalama notu README'de, CI'da imzasız derlenir.

    **HWID kilidi:** `HwidProvider` ham kimliği toplar → normalize (büyük harf; tire/boşluk/iki nokta temizlenir) → **HMAC-SHA256(salt, hwid)** (çıplak SHA-256 değil). Salt 32 bayt rastgele, yalnız bu makinede (`config/dyton_hwid.dat`). Karşılaştırma `MessageDigest.isEqual` (**sabit zamanlı**). Anahtar ile açılır: `unlock(String)`. `getHwidSource()` → `native | java | none`.

    **Cloud + Google Auth:** Google OAuth 2.0 **Authorization Code + PKCE**; client secret istemci uygulamasında tutulmaz. Token'lar OS keystore'unda (Linux: libsecret/kwallet · Win: DPAPI/Credential Manager · macOS: Keychain) ya da şifreli dosyada.
    Durum makinesi: `UNKNOWN → AUTHENTICATING → {VERIFIED | DENIED | ERROR | OFFLINE}`.
    **Offline degrade:** ağ yoksa mod **kilitlenmez** — yerel HMAC token (`<zaman>:<hmacHex>`, geçerlilik 10 dk, bağlam `dyton-cloud-v1`) ile degrade. `cloud_api_endpoint` config'ten okunur; **kendi sunucunu kurman gerekir** (README dağıtım notu).

    ---

    ## 11. BUILD / CI / DAĞITIM

    | İşlem | Komut |
    |---|---|
    | Tam build | `./build.sh` |
    | Profil build | `./build.sh --profile 26.3` (veya `1.21.5`) |
    | Hızlı denetim | `./qc.sh` — yalnız `javac`, gradle/daemon yok (~20 sn) |
    | Statik denetim | `./check.sh` |
    | Entegrasyon kapısı | `./qa.sh` |
    | Çoklu sürüm | `./scripts/build-all.sh` |
    | Native | `make -C native` (3 platform CI'da) |
    | Kernel | `make -C kernel` (opsiyonel; hata = uyarı) |
    | Paketleme | `./scripts/package.sh` → `dist/dyton-pro-plus-<ver>-<platform>.zip` |
    | Temizlik / Rapor | `./scripts/clean.sh` · `./tools/version_report.sh` |

    - Hedef sürüm `gradle.properties` → `minecraft_version`; `-Pminecraft_version=<sürüm>` ile override.
    - **Profil tablosu dışı sürüm istenirse build sessizce yanlış sürümü derlemez — net hata verir.**
    - Split source set: `src/main/java` tüm profillerde; `src/<sürüm>/java` yalnız ilgili profilde. Sürüm-özel mixin'ler `dyton.mixins.extra.json` ile temel `dyton.mixins.json`'a birleşir.

    ---

    ## 12. OBFUSCATION

    Kaynak tabanlı, `com.dyton.obfuscation.*`, **dağıtımda zorunlu** (CI artifact'i yalnız obfuscate edilmiş olur).

    `NameMangler` (anlamsız, kararlı hash tabanlı — rebuild'de aynı isim → aynı çıktı) · `StringCrypter` (AES-GCM, runtime lazy decrypt + cache) · `ControlFlowObfuscator` (flattening, opaque predicate, dead-code) · `ConstantPoolScrambler` (xor + runtime toplama) · `AntiTamper` (class-hash doğrulama) · `Watermark` (build-id damgası, leak tespiti) · `NativeGuard` · `ObfuscateCli` (`--in x.jar --out y.jar --profile aggressive`).

    **Kapsam:** 26.3'te Minecraft obfuscate değil → obfuscation **mod jar'ını ve native lib'i** hedefler, Mojang mappings'e dokunulmaz. Legacy profilde Minecraft obfuscation'a girmez.

    ---

    ## 13. QA KAPILARI (Q1–Q12 — `./qa.sh` tek PASS/FAIL raporu üretir)

    | # | Kapı |
    |---|---|
    | Q1 | Her profil temiz derlenir (`-Werror`) |
    | Q2 | **Modül registry parity** — hiçbir modül sınıfı kayıtsız değil |
    | Q3 | **Preset kapsamı** — yeni modüller preset'larda yer alıyor |
    | Q4 | Yapı: 100–200 klasör, ≤400 satır/ dosya, TODO/boş gövde yok |
    | Q5 | Mixin denetimi — hedef sınıf var, `mixins.extra.json` doğru |
    | Q6 | i18n kapsamı — 5 dilde aynı anahtar kümesi |
    | Q7 | **Native üçlüsü** — `.so`/`.dll`/`.dylib` CI'da derlenip gömülü |
    | Q8 | **Kernel opsiyonelliği** — kernel derlenmese bile build kırılmıyor |
    | Q9 | Tema round-trip — `CustomTheme` kaydet→oku→aynı |
    | Q10 | Config şema — her ayar şemada ve UI'da görünür |
    | Q11 | AI tool sınırı — yalnız izinli tool'lar, şema dışı yazamaz |
    | Q12 | `src/main/java` hiçbir sürüm-özel Minecraft import içermiyor |

    Her kapının çıktısı `plan.md`'ye yazılır.

    ---

    ## 14. ÖNCEKİ PROJEDEN DERSLER (bu promptta düzeltilmiş halleri)

    | Önceki proje | Burada |
    |---|---|
    | 26.3 hiç derlenmemiş (Yarn yok) | 26.3 birincil, Mojang mappings + remapsiz Loom → Q1 |
    | Ortak kod 1.21.1 API'sine göre yazılmış → 1.21.5 taşınamadı | Ortak kod yalnız compat arayüzlerine bağlı → Kural 5 + Q12 |
    | Kernel `getProtectedRegions()` boş → yol kapalı | Kernel opsiyonel + no-op fallback → Q8 |
    | Native sadece Linux | CI üç platformu derler → Q7 |
    | Tema oluşturma ekranı uygulanmamış (sadece log) | Gerçek ekran + round-trip → Q9 |
    | Modüller registry'ye girmemiş → erişilemez | Registry parity testi → Q2 |
    | AI sadece ayar seviyesinde | Workspace + canlı config patch → Q11 |
    | Cloud adresi ölü | README'de "kendi sunucunu kur" + offline degrade |
    | AI chat senkron HTTP | Async + timeout zorunlu |
    | Ayar keşfi config'e bağlı → yeni ayar görünmez | `ConfigSchema` tek kaynak → Q10 |
    | Preset'ler yeni modülleri kapsamıyor | Preset kapsam testi → Q3 |
    | Dokümantasyon bayat kalmış | Her faz sonunda `plan.md` + `docs/` güncellenir |
    | Obfuscation opsiyonel | Dağıtımda zorunlu |
    | Çeviriler eksik | i18n kapsam kapısı → Q6 |
    | Bypass "çalışıyor" garantisi veriyordu | Sunucu fingerprint + durum raporu, garanti yok |
    | TODO.md + `.dy`/`.dyton.json` ikilisi | TODO.md yok; `.dy` tek format |

    ---

    ## 15. PLAN ÇIKTISI (plan.md iskeleti)

    ```
    # DYTON PRO+ — Proje Planı
     1. PROJE ÖZETİ — amaç, kapsam, hedef sürümler, dağıtım biçimleri
     2. MİMARİ — katman diyagramı, bağımlılık kuralları
     3. MODÜL KATALOĞU — her modül: id, ad, kategori, ayarlar, kabul kriteri, dosya yolu, durum
     4. TEMA KATALOĞU — 42 UI + 9 dünya + custom creator + arka plan formatları
     5. YAPILANDIRMA — .dy şeması, preset'ler, şifreli varyant, migration
     6. SÜRÜM MATRİSİ — 26.3/26.2/26.1/1.21.5/1.21.11 + mappings + kaynak URL'leri
     7. NATIVE + KERNEL — JNI eşleştirme tablosu, kernel kontratı, platform matrisi
     8. GÜVENLİK MODELİ — HWID, Google OAuth, cloud durum makinesi, offline degrade
     9. AI — sağlayıcılar, tool API, canlı config patch, sınırlar
    10. BUILD VE DAĞITIM — pipeline, CI job'ları, artifact matrisi
    11. OBFUSCATION — bileşen tablosu, profiller, watermark
    12. QA KAPILARI — Q1–Q12, komut + PASS/FAIL geçmişi
    13. BİLİNEN SINIRLAMALAR — dürüst liste, güncellenir
    14. DOKÜMANTASYON HARİTASI — docs/ dosyaları
    15. FAZ PLANI — (- [ ]) adımlar, faz başına QA çıktısı
    ```

    **İlk sıra:** plan.md → build altyapısı (profil tablosu + split source set) → `core/` iskeleti → `compat/` + iki profil → ilk modüller (boş gövde **yok**) → `qc.sh`/`qa.sh` yeşil → ClickGUI + tema + logo → native → kernel (opsiyonel) → AI + hesap yöneticisi → obfuscation → dağıtım.

    **Logo:** `/home/alisafakaya/İndirilenler/dyton.png` → navbar. Dosya yoksa `assets/dyton/textures/logo.png` fallback üretilir; PNG/JPG/JPEG kabul, en-boy oranı korunur.

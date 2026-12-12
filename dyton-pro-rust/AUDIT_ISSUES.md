# DYTON PRO+ v2.1 (`dyton-pro-rust`) — Uçtan Uca Teknik Denetim & Çözüm Raporu

- **İncelenen Proje:** `/home/alisafakaya/dyton-pro-rust` (`dyton_pro v2.1.0`, Rust Edition 2024)
- **Hedef Motor:** Horizon 26.3 (`nightly-2026-12-06-11cd443`, `api = "0.2"`)
- **Doğrulanan Derleme:** `native-11cd443-26d874529dd3` (`horizon-launcher native-build --instance horizon --trust-native-code`, çıkış kodu `0`, 0 uyarı)
- **Doğrulanan Testler:** `cargo test --all-targets` → **50/50 geçti**, 0 uyarı.
- **Durum Özeti:**
  - **Kritik (P0):** 4/5 tamamen çözüldü (`P0-1`, `P0-2`, `P0-3`, `P0-4`), 1/5 kısmen çözüldü (`P0-5`: +8 modül canlı kancalara bağlandı, canlı modül sayısı 77 → **85**).
  - **Yüksek (P1):** 7/10 çözüldü (`P1-1`, `P1-2`, `P1-3`, `P1-4`, `P1-5`, `P1-8`, `P1-9`); 3/10 mimari/platform sınırında açık (`P1-6`, `P1-7`, `P1-10`).
  - **Orta (P2):** **8/8 tamamen çözüldü** (`P2-1`..`P2-8`).
  - **Düşük / Mimari & Dokümantasyon (P3):** 3/5 çözüldü (`P3-2`, `P3-3`, `P3-4`); 2/5 yapısal/sürüm notu olarak açık (`P3-1`, `P3-5`).

---

## 1. Kritik Sorunlar (P0)

### [ÇÖZÜLDÜ] P0-1. Sunucu ve Render İş Parçacıkları Arasında `Mutex` Çekişmesi & Kare Kırpışması (Flicker)
- **Dosya:** `src/lib.rs`
- **Çözüm:** `global_state()` `Mutex<DytonState>` yerine `RwLock<DytonState>` yapıldı. Tüm salt-okunur render/sorgu kancaları (`render_level_stage`, `compute_fov`, `compute_fog_color`, `render_fog`, `camera_submersion`, `camera_distance`, `camera_pose`, `tick_target_millis`, `living_knockback`, `explosion_knockback`, `critical_hit`, `living_fall`, `player_break_speed`, `food_level_changed`, `weather_change`) `with_state_try_read` paylaşmalı okuma kilidine geçirildi; `TryLockError::Poisoned` kurtarması eklendi.

### [ÇÖZÜLDÜ] P0-2. `render.rs` Blok Tarayıcısı Boş Sonuçta Saniyede 21.000 `String` Tahsisi Yapıyor
- **Dosya:** `src/features/render.rs`
- **Çözüm:** `BLOCK_KEY_CACHE: OnceLock<Mutex<HashMap<BlockKey, CachedBlockKind>>>` önbelleği eklendi (`classify_block_id_once` + `match_cached_block_kind`). Her `BlockKey` oturum boyunca en fazla 1 kez `String`'e çevrilir. `MAX_BLOCK_PROBES_PER_SCAN = 1800` ve koşulsuz `BLOCK_SCAN_INTERVAL_TICKS = 16` ile boş sonuç fırtınası ortadan kaldırıldı.

### [ÇÖZÜLDÜ] P0-3. Sohbetten `/dy` / `/dy gui` Yazınca ClickGUI Sessizce Açılmıyor
- **Dosya:** `src/lib.rs`, `src/gui.rs`, `src/state.rs`
- **Çözüm:** `/dy` ve `/dy gui` komutları `state.gui.open_gui_delay_ticks = 2` ile gecikmeli açılış planlıyor; `client_tick_pre` geri sayıp `flush_pending_screen_action` içinde açık vanilla ekran varsa önce `host.close_screen()` çağırarak `mod_screen_open("dyton_pro")` açıyor.

### [ÇÖZÜLDÜ] P0-4. `on_server_tick`, `on_living_fall` ve `on_food_level_changed` Çok Oyunculu / LAN'da Tüm Oyuncuları Etkiliyor
- **Dosya:** `src/features/movement.rs`, `src/features/combat.rs`, `src/lib.rs`, `src/state.rs`
- **Çözüm:** `state.local_player_uuid` ve `state.local_player_entity_id` her client tick'te dolduruluyor. `on_server_tick`, `on_living_fall`, `on_food_level_changed`, `on_player_tick_post_server`, `on_critical_hit` ve `on_attack_entity` yalnızca yerel oyuncuyu işleyecek şekilde filtrelendi.

### [KISMEN ÇÖZÜLDÜ] P0-5. 120 Modülden 43'ü Ölüydü → +8 Modül Canlı Kancalara Bağlandı (85/120 Canlı)
- **Dosya:** `src/gui.rs`, `src/features/render.rs`, `src/features/movement.rs`, `src/state.rs`
- **Yeni Bağlanan 8 Modül:** `middle_click_friend`, `reset_defaults`, `anti_spam`, `tps_hud`, `perf_monitor`, `inventory_hud`, `name_protect`, `auto_armor`.
- **Kalan 35 Modül:** Horizon `0.2` API sınırları (ör. paket ağı/Discord RPC/ses/sunucu bağlantısı) veya meta-etiket niteliğindeki tanılama/yapılandırma anahtarlarıdır; istenirse sonraki adımda menüden gizlenebilir veya API genişledikçe bağlanabilir.

---

## 2. Yüksek Öncelikli Sorunlar (P1)

### [ÇÖZÜLDÜ] P1-1. Özel Tuş Atamaları (`keybind`) Diske Kaydedilmiyor ve Geri Yüklenmiyor
- **Dosya:** `src/config.rs`
- **Çözüm:** `serialize_config` ve `deserialize_config` artık her modülün `keybind` değerini kaydedip geri yüklüyor (birim testle doğrulandı).

### [ÇÖZÜLDÜ] P1-2. Modül Kısayol Tuşları Sohbet / Envanter / Duraklatma Ekranlarında da Tetikleniyor
- **Dosya:** `src/gui.rs`, `src/features/combat.rs`, `.horizon/sdk/api/crates/horizon-mod-api/src/lib.rs`
- **Çözüm:** `host.playing() && host.screen_title().is_none() && host.mod_screen().is_none()` koruması hem RShift/Insert hem modül kısayollarına hem de `combat.rs` aktif vuruş/döndürme döngüsüne eklendi.

### [ÇÖZÜLDÜ] P1-3. `on_attack_entity` Dost Kontrolü Oyuncu Adı Yerine Varlık Türünü Kontrol Ediyor
- **Dosya:** `src/features/combat.rs`
- **Çözüm:** `host.entity(event.entity as u32)` → `ent.name(host)` (ve `server_players()` yedeği) üzerinden gerçek oyuncu/varlık adı çözülüp `state.is_friend(&name)` ile karşılaştırılıyor.

### [ÇÖZÜLDÜ] P1-4. `fast_place` ve Manuel `auto_tool` `host.is_key_down("key.mouse.*")` Kullanıyor
- **Dosya:** `src/lib.rs`, `src/state.rs`, `src/features/movement.rs`
- **Çözüm:** `mouse_button_pre` kancasından `state.move_state.mouse_left_down` / `mouse_right_down` canlı izleniyor ve `fast_place` ile manuel `auto_tool` doğrudan bu bayrakları okuyor.

### [ÇÖZÜLDÜ] P1-5. `screen_mouse_scrolled_pre` ve `mouse_scrolling` Çift Kaydırma (Double Scroll) Riski
- **Dosya:** `src/gui.rs`
- **Çözüm:** `UiRuntime::last_scroll_ms` ile 4ms tekilleştirme penceresi eklendi; aynı tekerlek olayında çift kaydırma engellendi.

### [AÇIK — MİMARİ] P1-6. `client_tick_pre` İçinden `click_mapping` Çağrılırken `LOCKED_ON_THREAD`
- **Dosya:** `src/lib.rs`, `src/features/combat.rs`
- **Not:** Mevcut `LOCKED_ON_THREAD` kilitlenmeyi güvenle önlüyor ve 10 dakikalık gerçek oyun koşusunda sorunsuz çalıştı. İleride kilit-dışı `TickActions` kuyruğuna geçirilebilir.

### [AÇIK — PLATFORM SINIRI] P1-7. Uzak Çok Oyunculu (Remote MP) Sunucularda `ServerHost` Kancalarının Çalışmaması
- **Dosya:** `src/features/movement.rs`, `src/features/combat.rs`
- **Not:** `ServerHost` kancaları Horizon tasarım gereği yalnızca entegre tek oyunculu veya modlu Horizon sunucusunda çalışır; uzak vanilla/Paper sunucularda istemci tarafı yedekleri (`velocity`, `fly`, `speed`, `auto_totem`, `fullbright` sis mesafesi) devrededir.

### [ÇÖZÜLDÜ] P1-8. `speed` Modülü Tuş Bırakıldığında Geri Tepme ve Zıplama Momentumunu Öldürüyor
- **Dosya:** `src/features/movement.rs`
- **Çözüm:** Sıfır-kayma frenlemesi yalnızca oyuncu yerdeyken (`moving || grounded`) uygulanacak şekilde sınırlandı; havadaki zıplama ve knockback momentumu korunuyor.

### [ÇÖZÜLDÜ] P1-9. Kayıtlı Ama Hiç Okunmayan 3 Modül Ayarı (`gamma`, `sky_color`, `notify`)
- **Dosya:** `src/features/render.rs`, `src/state.rs`
- **Çözüm:** `fullbright.gamma` sis mesafesini ölçekliyor, `world_theme.sky_color` atmosferik üst gökyüzü tonlaması çiziyor, modül bazlı `notify` ayarı `set_enabled` bildirimlerini kontrol ediyor.

### [AÇIK — KAPSAM] P1-10. `I18nCatalog` ve 6 Dil Desteği Tamamen Kopuk
- **Dosya:** `src/config.rs`, `src/gui.rs`
- **Not:** ClickGUI ve HUD şu an tutarlı Türkçe metinlerle çalışmaktadır; tam 6 dil çeviri tablosu ayrı bir yerelleştirme çalışması gerektirir.

---

## 3. Orta Öncelikli Sorunlar (P2 — 8/8 Çözüldü)

- **[ÇÖZÜLDÜ] P2-1:** `default_config_path()` artık `HORIZON_HOME` / `XDG_DATA_HOME` destekliyor ve `save_to_disk` geçici dosya + `fs::rename` ile atomik yazım yapıyor (`src/config.rs`).
- **[ÇÖZÜLDÜ] P2-2:** Her UI tıklamasındaki senkron disk yazımı kaldırıldı; kayıt `auto_save` + `[Kaydet]` / `/dy save` üzerinden yürür (`src/gui.rs`).
- **[ÇÖZÜLDÜ] P2-3:** `"AutoMine"` → `"auto_mine"` olarak normalize edildi ve geriye dönük `canonical_id` takma adı eklendi (`src/state.rs`, `src/features/movement.rs`).
- **[ÇÖZÜLDÜ] P2-4:** `handle_camera_distance`, `fov_modifier` modülünden ayrıldı (`src/features/render.rs`).
- **[ÇÖZÜLDÜ] P2-5:** `320x200` dar ekranlarda `search_rect` ile `theme_rect` çakışması düzeltildi ve birim testle doğrulandı (`src/gui.rs`).
- **[ÇÖZÜLDÜ] P2-6:** `click_gui` kapatıldığında RShift menüyü açmaz; özel atanan `click_gui` tuşu da tanınır (`src/gui.rs`).
- **[ÇÖZÜLDÜ] P2-7:** `JsonParser::parse_str` artık `\uXXXX`, `\b`, `\f` kaçışlarını doğru ayrıştırıyor (`src/config.rs`).
- **[ÇÖZÜLDÜ] P2-8:** `fly` varsayılan kipi `"both"` yapıldı; sunucu tarafında `ab.flying = true` anında başlatılıyor ve yetenek uçuşu aktifken gereksiz istemci hız itmesi atlanıyor (`src/state.rs`, `src/features/movement.rs`).

---

## 4. Düşük Öncelikli / Mimari & Dokümantasyon Sorunları (P3)

- **[AÇIK — REFAKTÖR] P3-1:** Monolitik dosyaların (`gui.rs`, `combat.rs`, `render.rs`, `movement.rs`) alt modüllere bölünmesi isteğe bağlı sonraki bakım adımı olarak bırakıldı.
- **[ÇÖZÜLDÜ] P3-2:** `README.md` mevcut saf `mod_api::Hooks` + `11cd443` mimarisine göre tamamen güncellendi.
- **[ÇÖZÜLDÜ] P3-3:** Tekrarlanabilir `scripts/package-hmod.sh` betiği eklendi (test + temiz `.hmod` paketleme + her iki Horizon örneğine kurulum).
- **[ÇÖZÜLDÜ] P3-4:** `TOGGLE_DEBOUNCE_MS` ve `GUI_DEBOUNCE_MS` tek `200ms` sabitinde birleştirildi (`src/state.rs`, `src/gui.rs`).
- **[AÇIK — SÜRÜM NOTU] P3-5:** Horizon nightly commit'i güncellendiğinde `horizon-mod.toml` içindeki `[native] horizon` sabiti güncellenerek `scripts/package-hmod.sh` + `native-build` yeniden çalıştırılmalıdır.

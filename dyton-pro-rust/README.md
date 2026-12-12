# DYTON PRO+ v2.1 — Horizon 26.3 Native Rust Mod (`dyton_pro`)

<p>
  <strong>Languages / Diller:</strong>
  <a href="#türkçe">Türkçe</a> ·
  <a href="#english">English</a> ·
  <a href="#deutsch">Deutsch</a> ·
  <a href="#русский">Русский</a> ·
  <a href="#español">Español</a> ·
  <a href="#français">Français</a>
</p>

---

## Türkçe

Horizon 26.3 (`nightly-2026-12-06-11cd443`, `api = "0.2"`) Native Rust Mod SDK'sı üzerinde saf Rust (Edition 2024, sıfır harici `crates.io` bağımlılığı, sıfır `[[inject]]` / `[[native.mixin]]`) ile yazılmış **138 modüllük** oyun içi sistem, 3B PBR VFX ve glassmorphism arayüz motoru.

### Mimari Özeti

- **`horizon-mod.toml`**: Horizon `0.2` mod bildirimi (`side = "both"`, `capabilities = ["registries"]`, `prebuilt-api` hızlı derleme uyumlu).
- **`src/lib.rs`**: `RwLock<DytonState>` tabanlı eşzamanlı durum kilidi (`with_state`, `with_state_try`, `with_state_try_read`), aynı iş parçacığı kilitlenme koruması (`LOCKED_ON_THREAD`), `catch_unwind` FFI kurtarma ve ertelenmiş ekran açma/kapama (`flush_pending_screen_action`) ile tüm `mod_api::Hooks` yönlendirmeleri.
- **`src/state.rs`**: 11 kategoride toplam **138 modül** tanımı, 12 renk teması, 7 hazır profil, geriye dönük kimlik uyumu (`AutoMine` -> `auto_mine`), sunucu senkron bayrakları (`ServerFlags`) ve `reset_to_defaults`.
- **`src/config.rs`**: Sıfır bağımlılıklı JSON serileştirici/ayrıştırıcı (`\uXXXX` destekli), tuş atamaları (`keybind`) kalıcılığı, `HORIZON_HOME` / `XDG_DATA_HOME` uyumlu yol seçimi ve atomik disk yazımı (geçici dosya + `rename`).
- **`src/gui_primitives.rs` & `src/font.rs`**: Rise 6 / Nursultan (Nurik) / Corz tarzı 2B vektörel glassmorphism motoru (yuvarlatılmış cam yüzeyler, çok katmanlı gölge, ortam parlama küreleri, kapsül switch ve dual-accent pill slider'lar, 11 kategori vektör ikonu, DYTON elmas amblemi) ve gömülü anti-aliased Inter SemiBold / Mono tipografi motoru.
- **`src/gui.rs`**: Glassmorphic ClickGUI (`RShift` / `Insert` 200ms debounce, açık vanilla ekranlarda güvenli koruma), akıcı kayan kategori göstergesi, canlı arama, sağ çekmece ayar denetçisi, `/dy` & `.dy` sohbet komut motoru (`open_gui_delay_ticks` ile gecikmeli güvenli açılış), `anti_spam`, `middle_click_friend` ve `reset_defaults`.
- **`src/features/vfx.rs` & `src/features/vfx_models.rs`**: Blender 5.3.0 ile üretilmiş pürüzsüz 3B PBR kozmetik ve parçacık motoru + `assets/dyton_realistic_pro.hshader` Vulkan WGSL gökyüzü shader paketi (Nebula, Aurora, Plasma, Realistic).
- **`src/features/combat.rs`**: `KillAura`, `TriggerBot`, `AimAssist`, `BowAimbot`, `Velocity` (sunucu + istemci fallback), `Criticals`, `Reach`, `AutoTotem`, `ShieldBreaker`, `CrystalAura`, `Surround`, `AnchorAura` ve gerçek hedef ismiyle arkadaş koruması.
- **`src/features/movement.rs`**: `Fly` (`both` varsayılanı), `Speed` (havada sıfır-kayma korumalı), `Sprint`, `AutoWalk`, `SafeWalk`, `NoFall`, `Step`, `Jesus`, `Spider`, `Scaffold`, `BoatSteer`, `Freecam`, `Fullbright`, `FastBreak`, `FastPlace`, `Nuker`, `AutoFarm`, `AutoMine`, `AutoTool`, `AutoEat`, `AutoArmor`, `AntiAfk`, `TimeChanger`, `WeatherControl`, `AntiHunger`, `AutoRespawn`, `PortalChat`, `NoRotate`, `Timer` — tüm sunucu kancaları yalnızca yerel oyuncu UUID/ID'si için çalışır.
- **`src/features/render.rs`**: `BlockKey` önbellekli (`OnceLock<Mutex<HashMap<BlockKey, CachedBlockKind>>>`) 3B GPU ESP/Chams/Tracers/BlockHighlight/Trails/Waypoints, 2B HUD (`ArrayList`, `Watermark`, `Coords`, `FPS`, `TPS`, `PerfMonitor`, `InventoryHUD`, `Nametags`, `Radar`, `TargetHUD`, `Keystrokes`, `Crosshair+`, `HitMarker`, `Notifications`, `NameProtect`), FOV, sis (`Fullbright` gamma destekli) ve `WorldTheme` gökyüzü tonlaması.
- **`src/math.rs`**: 3B vektör, açı sarma/yumuşatma, AABB ve mermi yönlendirme matematiği.

### Test, Paketleme ve Horizon Derlemesi

```bash
# Tüm birim testlerini çalıştır (yerel SDK aynası ile)
cargo test --all-targets

# Test + temiz dyton_pro.hmod paketleme + Horizon instance'larına kurulum
./scripts/package-hmod.sh

# Horizon Launcher ile gerçek 11cd443 native-build derlemesi
/home/alisafakaya/İndirilenler/horizon-launcher native-build --instance horizon --trust-native-code
```

### Sorumluluk Reddi (Disclaimer)

> **Önemli Uyarı:** Bu proje yalnızca **eğitim, araştırma, tek oyunculu (singleplayer) deneyim ve izinli özel/yerel test sunucuları** için geliştirilmiştir.

- Bu yazılımın kullanımından doğabilecek her türlü **hesap yasaklanması (ban), sunucu cezası, veri kaybı veya diğer doğrudan/dolaylı sonuçlardan tamamen kullanıcı sorumludur.**
- Geliştiriciler ve katkıda bulunanlar, yazılımın üçüncü taraf çok oyunculu sunucularda sunucu kurallarına veya hizmet şartlarına (ToS) aykırı şekilde kullanılmasını teşvik etmez ve bu tür kullanımlardan **hiçbir şekilde sorumluluk kabul etmez.**
- Yazılım **"OLDUĞU GİBİ" (AS IS)** sunulur; satılabilirlik, belirli bir amaca uygunluk veya hatasızlık dahil hiçbir açık veya zımni garanti verilmez.
- Bu projeyi indirerek, derleyerek veya çalıştırarak yukarıdaki tüm koşulları kabul etmiş sayılırsınız.

### Lisans

Bu proje **MIT Lisansı** altında lisanslanmıştır. Ayrıntılar için [LICENSE](./LICENSE) dosyasına bakınız.

---

## English

A **138-module** in-game system, 3D PBR VFX, and glassmorphism UI engine written in pure Rust (Edition 2024, zero external `crates.io` dependencies, zero `[[inject]]` / `[[native.mixin]]`) on top of the Horizon 26.3 (`nightly-2026-12-06-11cd443`, `api = "0.2"`) Native Rust Mod SDK.

### Architecture Overview

- **`horizon-mod.toml`**: Horizon `0.2` mod manifest (`side = "both"`, `capabilities = ["registries"]`, compatible with fast `prebuilt-api` builds).
- **`src/lib.rs`**: `RwLock<DytonState>` concurrent state lock (`with_state`, `with_state_try`, `with_state_try_read`), same-thread re-entrancy guard (`LOCKED_ON_THREAD`), `catch_unwind` FFI recovery, and deferred screen open/close (`flush_pending_screen_action`) dispatching all `mod_api::Hooks`.
- **`src/state.rs`**: **138 modules** across 11 categories, 12 color themes, 7 presets, backward-compatible ID aliases (`AutoMine` -> `auto_mine`), server sync flags (`ServerFlags`), and `reset_to_defaults`.
- **`src/config.rs`**: Zero-dependency JSON serializer/parser (with `\uXXXX` support), persistent keybinds, `HORIZON_HOME` / `XDG_DATA_HOME` path resolution, and atomic disk writes (temp file + `rename`).
- **`src/gui_primitives.rs` & `src/font.rs`**: Rise 6 / Nursultan / Corz-inspired 2D vector glassmorphism engine (anti-aliased rounded glass surfaces, multi-layer drop shadows, breathing dual-accent ambient glow orbs, capsule toggle switches, dual-tone pill sliders, 11 vector category icons, custom DYTON diamond emblem) plus embedded anti-aliased Inter SemiBold / Mono typography.
- **`src/gui.rs`**: Glassmorphic ClickGUI (`RShift` / `Insert` with 200ms debounce and vanilla screen guard), smoothly gliding category indicator, live cross-category search, right-hand settings inspector drawer, `/dy` & `.dy` chat command engine, `anti_spam`, `middle_click_friend`, and `reset_defaults`.
- **`src/features/vfx.rs` & `src/features/vfx_models.rs`**: Smooth 3D PBR cosmetics & particle engine modeled in Blender 5.3.0 + `assets/dyton_realistic_pro.hshader` Vulkan WGSL sky shader pack (Nebula, Aurora, Plasma, Realistic).
- **`src/features/combat.rs`**: `KillAura`, `TriggerBot`, `AimAssist`, `BowAimbot`, `Velocity` (server + client fallback), `Criticals`, `Reach`, `AutoTotem`, `ShieldBreaker`, `CrystalAura`, `Surround`, `AnchorAura`, and real-name friend protection.
- **`src/features/movement.rs`**: `Fly`, `Speed`, `Sprint`, `AutoWalk`, `SafeWalk`, `NoFall`, `Step`, `Jesus`, `Spider`, `Scaffold`, `BoatSteer`, `Freecam`, `Fullbright`, `FastBreak`, `FastPlace`, `Nuker`, `AutoFarm`, `AutoMine`, `AutoTool`, `AutoEat`, `AutoArmor`, `AntiAfk`, `TimeChanger`, `WeatherControl`, `AntiHunger`, `AutoRespawn`, `PortalChat`, `NoRotate`, `Timer` — server hooks are strictly scoped to the local player UUID/ID.
- **`src/features/render.rs`**: `BlockKey`-cached 3D GPU ESP/Chams/Tracers/BlockHighlight/Trails/Waypoints, 2D HUD (`ArrayList`, `Watermark`, `Coords`, `FPS`, `TPS`, `PerfMonitor`, `InventoryHUD`, `Nametags`, `Radar`, `TargetHUD`, `Keystrokes`, `Crosshair+`, `HitMarker`, `Notifications`, `NameProtect`), FOV, fog, and `WorldTheme` sky synchronization.
- **`src/math.rs`**: 3D vectors, angle wrapping/smoothing, AABB intersection, and ballistic projectile lead math.

### Build, Test & Packaging

```bash
# Run all unit tests (against the local SDK mirror)
cargo test --all-targets

# Test + package clean dyton_pro.hmod + install to Horizon instances
./scripts/package-hmod.sh

# Real Horizon 11cd443 native-build via Horizon Launcher
/home/alisafakaya/İndirilenler/horizon-launcher native-build --instance horizon --trust-native-code
```

### Disclaimer

> **Important Notice:** This project is developed strictly for **educational purposes, technical research, singleplayer experimentation, and authorized private/local test servers**.

- The user assumes **full and sole responsibility** for any consequences resulting from the use of this software, including account bans, server penalties, data loss, or any direct/indirect damages.
- The authors and contributors do not encourage or condone using this software on third-party multiplayer servers in violation of server rules or Terms of Service (ToS), and **accept no liability whatsoever** for such use.
- This software is provided **"AS IS"**, without warranty of any kind, express or implied, including but not limited to warranties of merchantability, fitness for a particular purpose, or non-infringement.
- By downloading, compiling, or running this project, you acknowledge and agree to all terms above.

### License

This project is licensed under the **MIT License**. See [LICENSE](./LICENSE) for details.

---

## Deutsch

<details>
<summary><strong>Deutsche Version anzeigen (Übersicht, Haftungsausschluss &amp; Lizenz)</strong></summary>

### Überblick

Eine in reinem Rust (Edition 2024, null externe `crates.io`-Abhängigkeiten, null `[[inject]]` / `[[native.mixin]]`) entwickelte **138-Module**-Engine mit 3D-PBR-VFX, Vulkan-WGSL-Sky-Shader (`dyton_realistic_pro.hshader`) und Glassmorphism-ClickGUI für das Horizon 26.3 (`nightly-2026-12-06-11cd443`, `api = "0.2"`) Native Rust Mod SDK.

### Haftungsausschluss

> **Wichtiger Hinweis:** Dieses Projekt dient ausschließlich **Bildungszwecken, technischer Forschung, Einzelspieler-Tests sowie autorisierten privaten/lokalen Testservern**.

- Der Benutzer trägt die **alleinige Verantwortung** für sämtliche Folgen aus der Nutzung dieser Software (einschließlich Kontosperrungen/Bans, Serverstrafen, Datenverlust oder direkter/indirekter Schäden).
- Die Entwickler und Mitwirkenden fördern keine Nutzung auf fremden Mehrspieler-Servern entgegen den jeweiligen Serverregeln oder Nutzungsbedingungen (AGB/ToS) und **übernehmen keinerlei Haftung** für eine solche Verwendung.
- Die Software wird **„WIE BESEHEN“ (AS IS)** ohne jegliche ausdrückliche oder stillschweigende Gewährleistung bereitgestellt.
- Durch das Herunterladen, Kompilieren oder Ausführen dieses Projekts stimmen Sie diesen Bedingungen vollständig zu.

### Lizenz

Veröffentlicht unter der **MIT-Lizenz** — siehe [LICENSE](./LICENSE).

</details>

## Русский

<details>
<summary><strong>Открыть версию на русском языке (Обзор, Отказ от ответственности и Лицензия)</strong></summary>

### Обзор

Игровой движок из **138 модулей** с 3D PBR VFX, Vulkan WGSL шейдером неба (`dyton_realistic_pro.hshader`) и glassmorphism ClickGUI, написанный на чистом Rust (Edition 2024, без внешних зависимостей `crates.io`, без `[[inject]]` / `[[native.mixin]]`) для Horizon 26.3 (`nightly-2026-12-06-11cd443`, `api = "0.2"`) Native Rust Mod SDK.

### Отказ от ответственности

> **Важное предупреждение:** Данный проект создан исключительно в **образовательных и исследовательских целях, для одиночной игры (singleplayer) и авторизованных приватных/локальных тестовых серверов**.

- Пользователь несёт **полную и единоличную ответственность** за любые последствия использования данного ПО, включая блокировки аккаунтов (баны), санкции серверов, потерю данных и любой прямой или косвенный ущерб.
- Разработчики и участники проекта не поощряют использование данного ПО на сторонних многопользовательских серверах с нарушением правил серверов или Условий использования (ToS) и **не несут никакой ответственности** за подобные действия.
- Программное обеспечение предоставляется **«КАК ЕСТЬ» (AS IS)** без каких-либо явных или подразумеваемых гарантий.
- Скачивая, собирая или запуская этот проект, вы подтверждаете согласие со всеми вышеизложенными условиями.

### Лицензия

Проект распространяется по **лицензии MIT** — подробности в файле [LICENSE](./LICENSE).

</details>

## Español

<details>
<summary><strong>Ver versión en español (Resumen, Aviso Legal y Licencia)</strong></summary>

### Resumen

Motor de **138 módulos**, efectos visuales 3D PBR, shader de cielo Vulkan WGSL (`dyton_realistic_pro.hshader`) e interfaz ClickGUI glassmorphism desarrollado en Rust puro (Edition 2024, cero dependencias externas de `crates.io`, cero `[[inject]]` / `[[native.mixin]]`) sobre el SDK nativo de Horizon 26.3 (`nightly-2026-12-06-11cd443`, `api = "0.2"`).

### Aviso Legal (Exención de Responsabilidad)

> **Aviso Importante:** Este proyecto se ha desarrollado exclusivamente con fines **educativos, de investigación técnica, juego en solitario (singleplayer) y servidores de prueba privados/locales autorizados**.

- El usuario asume la **responsabilidad total y exclusiva** por cualquier consecuencia derivada del uso de este software, incluyendo bloqueos de cuenta (bans), sanciones en servidores, pérdida de datos o daños directos o indirectos.
- Los autores y colaboradores no fomentan el uso de este software en servidores multijugador de terceros infringiendo sus normas o Términos de Servicio (ToS) y **no asumen responsabilidad alguna** por dicho uso.
- El software se proporciona **«TAL CUAL» (AS IS)**, sin garantía de ningún tipo, expresa o implícita.
- Al descargar, compilar o ejecutar este proyecto, usted acepta íntegramente las condiciones anteriores.

### Licencia

Distribuido bajo la **Licencia MIT** — consulte [LICENSE](./LICENSE) para más detalles.

</details>

## Français

<details>
<summary><strong>Afficher la version française (Aperçu, Clause de non-responsabilité et Licence)</strong></summary>

### Aperçu

Moteur de **138 modules** avec effets 3D PBR, shader de ciel Vulkan WGSL (`dyton_realistic_pro.hshader`) et interface ClickGUI glassmorphism écrit en Rust pur (Edition 2024, zéro dépendance externe `crates.io`, zéro `[[inject]]` / `[[native.mixin]]`) pour le SDK natif Horizon 26.3 (`nightly-2026-12-06-11cd443`, `api = "0.2"`).

### Clause de non-responsabilité

> **Avertissement important :** Ce projet est conçu uniquement à des fins **éducatives, de recherche technique, d'utilisation en solo (singleplayer) et sur des serveurs de test privés/locaux autorisés**.

- L'utilisateur assume l'**entière et unique responsabilité** de toute conséquence liée à l'utilisation de ce logiciel, y compris les bannissements de compte, sanctions de serveurs, pertes de données ou tout dommage direct ou indirect.
- Les auteurs et contributeurs n'encouragent pas l'utilisation de ce logiciel sur des serveurs multijoueurs tiers en violation des règles ou des Conditions d'Utilisation (ToS) et **déclinent toute responsabilité** à cet égard.
- Le logiciel est fourni **« EN L'ÉTAT » (AS IS)**, sans garantie d'aucune sorte, expresse ou implicite.
- En téléchargeant, compilant ou exécutant ce projet, vous acceptez l'ensemble des conditions ci-dessus.

### Licence

Publié sous **licence MIT** — voir le fichier [LICENSE](./LICENSE).

</details>

//! Port registry: one [`PortConfig`] per supported port, mirrored 1:1 from
//! `src/main/registry/index.ts` and `src/main/registry/ports/*.ts` on the
//! `main` branch. Entries are kept in the same order as `REGISTRY_PORTS` in
//! `index.ts` (the reference registry currently contains 28 ports).
//!
//! Public API is frozen; see `docs/rust-port-plan.md`.

use std::sync::LazyLock;

use crate::models::{
    ModLayout, ModSourceConfig, Platform, PlatformMap, PortConfig, PortModsConfig, RepoHost,
    RomHandling, RomSpec, ValidHashes,
};

pub fn ports() -> &'static [PortConfig] {
    static PORTS: LazyLock<Vec<PortConfig>> = LazyLock::new(|| {
        vec![
            // 1. src/main/registry/ports/shipwright.ts
            port("shipwright", "Ship of Harkinian", "HarbourMasters/Shipwright")
                .description("A PC port of Ocarina of Time")
                .assets(
                    Some("*Win64*.zip"),
                    Some("*Mac*.zip"),
                    Some("{SoH-*.appimage,*Linux*.zip}"),
                )
                .executable(
                    Some("soh.exe"),
                    Some("soh.app"),
                    Some("{SoH-*.appimage,soh.appimage}"),
                )
                .rom(rom_sha1(
                    true,
                    &[".z64", ".n64", ".v64"],
                    &[
                        "328a1f1beba30ce5e178f031662019eb32c5f3b5",
                        "cfbb98d392e4a9d39da8285d10cbef3974c2f012",
                        "0227d7c0074f2d0ac935631990da8ec5914597b4",
                        "f46239439f59a2a594ef83cf68ef65043b1bffe2",
                        "cee6bc3c2a634b41728f2af8da54d9bf8cc14099",
                        "079b855b943d6ad8bd1eb026c0ed169ecbdac7da",
                        "50bebedad9e0f10746a52b07239e47fa6c284d03",
                        "cfecfdc58d650e71a200c81f033de4e6d617a9f6",
                        "ad69c91157f6705e8ab06c79fe08aad47bb57ba7",
                        "d3ecb253776cd847a5aa63d859d8c89a2f37b364",
                        "41b3bdc48d98c48529219919015a1af22f5057c2",
                        "c892bbda3993e66bd0d56a10ecd30b1ee612210f",
                        "dbfc81f655187dc6fefd93fa6798face770d579d",
                        "fa5f5942b27480d60243c2d52c0e93e26b9e6b86",
                        "b82710ba2bd3b4c6ee8aa1a7e9acf787dfc72e9b",
                        "8b5d13aac69bfbf989861cfdc50b1d840945fc1d",
                        "0769c84615422d60f16925cd859593cdfa597f84",
                        "2ce2d1a9f0534c9cd9fa04ea5317b80da21e5e73",
                        "dd14e143c4275861fe93ea79d0c02e36ae8c6c2f",
                    ],
                ))
                .preserve_on_update(&[
                    "shipofharkinian.json",
                    "shipofharkinian.ini",
                    "*.o2r",
                    "*.otr",
                    "mods/**",
                    "Randomizer/**",
                ])
                .mods(gamebanana_mods(16121))
                .notes(
                    "Verified against 9.2.3 and 9.3.3: legacy Linux ZIP contains soh.appimage; \
                     newer releases ship a standalone SoH-*.appimage. ROM is placed next to the \
                     appimage; the game runs its own asset extraction on first launch.",
                )
                .build(),
            // 2. src/main/registry/ports/2ship2harkinian.ts
            port(
                "2ship2harkinian",
                "2 Ship 2 Harkinian",
                "HarbourMasters/2ship2harkinian",
            )
            .description("A PC port of Majora’s Mask")
            .assets(
                Some("*Win64*.zip"),
                Some("*Mac*.zip"),
                Some("*Linux*.zip"),
            )
            .executable(
                Some("2ship.exe"),
                Some("2ship.app"),
                Some("2ship.appimage"),
            )
            .rom(rom_sha1(
                true,
                &[".z64", ".n64", ".v64"],
                &[
                    "d6133ace5afaa0882cf214cf88daba39e266c078",
                    "9743aa026e9269b339eb0e3044cd5830a440c1fd",
                ],
            ))
            .preserve_on_update(&[
                "2ship2harkinian.json",
                "2ship2harkinian.ini",
                "*.o2r",
                "*.otr",
                "mods/**",
                "Randomizer/**",
            ])
            .mods(gamebanana_mods(20371))
            .notes(
                "Verified against 5.0.0: Linux zip contains 2ship.appimage. ROM is placed \
                 next to the appimage; the game runs its own asset extraction on first launch.",
            )
            .build(),
            // 3. src/main/registry/ports/starship.ts
            port("starship", "Starship", "HarbourMasters/Starship")
                .description("A PC port of Star Fox 64")
                .assets(Some("*Windows*.zip"), None, Some("*Linux*.zip"))
                .executable(Some("starship.exe"), None, Some("starship.appimage"))
                .rom(rom_sha1(
                    true,
                    &[".z64"],
                    &[
                        "d8b1088520f7c5f81433292a9258c1184afa1457",
                        "09f0d105f476b00efa5303a3ebc42e60a7753b7a",
                    ],
                ))
                .preserve_on_update(&[
                    "starship.cfg.json",
                    "starship.cfg.ini",
                    "*.o2r",
                    "*.otr",
                    "mods/**",
                    "Randomizer/**",
                ])
                .mods(gamebanana_mods(21612))
                .notes(
                    "Verified against v2.0.0: Linux zip contains starship.appimage. Supports US \
                     1.0 / US 1.1 ROMs; the game runs its own O2R extraction. No macOS release is \
                     published.",
                )
                .build(),
            // 4. src/main/registry/ports/ghostship.ts
            port("ghostship", "Ghostship", "HarbourMasters/Ghostship")
                .description("A PC port of Super Mario 64")
                .assets(
                    Some("*Win64*.zip"),
                    Some("*Mac*.zip"),
                    Some("*Linux*.zip"),
                )
                .executable(
                    Some("ghostship.exe"),
                    Some("ghostship.app"),
                    Some("ghostship.appimage"),
                )
                .rom(rom_sha1(
                    true,
                    &[".z64"],
                    &[
                        "9bef1128717f958171a4afac3ed78ee2bb4e86ce",
                        "8a20a5c83d6ceb0f0506cfc9fa20d8f438cafe51",
                    ],
                ))
                .preserve_on_update(&[
                    "ghostship.cfg.json",
                    "ghostship.cfg.ini",
                    "*.o2r",
                    "*.otr",
                    "mods/**",
                ])
                .mods(gamebanana_mods(24131))
                .notes(
                    "Verified against 2.0.0: Linux zip contains ghostship.appimage. Supports the \
                     US and JP SM64 ROMs; the game runs its own O2R extraction.",
                )
                .build(),
            // 5. src/main/registry/ports/spaghettiKart.ts
            port("spaghetti-kart", "SpaghettiKart", "HarbourMasters/SpaghettiKart")
                .description("A PC port of Mario Kart 64")
                .assets(
                    Some("*Windows*.zip"),
                    Some("*Mac*.zip"),
                    Some("*Linux*.zip"),
                )
                .executable(
                    Some("Spaghettify.exe"),
                    Some("Spaghettify.app"),
                    Some("spaghetti.appimage"),
                )
                .rom(rom_sha1(
                    true,
                    &[".z64"],
                    &["579c48e211ae952530ffc8738709f078d5dd215e"],
                ))
                .preserve_on_update(&[
                    "spaghettify.cfg.json",
                    "spaghettify.cfg.ini",
                    "*.o2r",
                    "*.otr",
                    "mods/**",
                ])
                .mods(gamebanana_mods(22970))
                .notes(
                    "Verified against 1.0.0: Linux zip contains spaghetti.appimage. Supports the \
                     US MK64 ROM only. The in-game ROM picker on Linux needs zenity or kdialog \
                     installed.",
                )
                .build(),
            // 6. src/main/registry/ports/lighthouse.ts
            port("lighthouse", "Lighthouse", "HarbourMasters/Lighthouse")
                .description("A PC port of Banjo-Kazooie")
                .assets(
                    Some("*Win64*.zip"),
                    Some("*Mac*.zip"),
                    Some("*Linux*.zip"),
                )
                .executable(
                    Some("lighthouse.exe"),
                    Some("lighthouse.app"),
                    Some("lighthouse.appimage"),
                )
                .rom(rom_sha1(
                    true,
                    &[".z64"],
                    &[
                        "1fe1632098865f639e22c11b9a81ee8f29c75d7a",
                        "ded6ee166e740ad1bc810fd678a84b48e245ab80",
                        "90726d7e7cd5bf6cdfd38f45c9acbf4d45bd9fd8",
                        "bb359a75941df74bf7290212c89fbc6e2c5601fe",
                    ],
                ))
                .preserve_on_update(&[
                    "lighthouse.cfg.json",
                    "lighthouse.cfg.ini",
                    "*.o2r",
                    "*.otr",
                    "mods/**",
                ])
                .mods(gamebanana_mods(25172))
                .notes(
                    "Verified against 1.0.3: Linux zip contains lighthouse.appimage. Supports US \
                     1.0, US 1.1, JP and PAL Banjo-Kazooie ROMs; the game runs its own O2R \
                     extraction.",
                )
                .build(),
            // 7. src/main/registry/ports/paperboat.ts
            port("paperboat", "PaperBoat", "HarbourMasters/PaperBoat")
                .description("A PC port of Paper Mario")
                .assets(Some("*Win64*.zip"), None, Some("*Linux*.zip"))
                .executable(Some("Paperboat.exe"), None, Some("Paperboat.AppImage"))
                .rom(rom_sha1(
                    true,
                    &[".z64"],
                    &["3837f44cda784b466c9a2d99df70d77c322b97a0"],
                ))
                .preserve_on_update(&[
                    "paperboat.cfg.json",
                    "paperboat.cfg.ini",
                    "*.o2r",
                    "*.otr",
                    "mods/**",
                ])
                .notes(
                    "Verified against 1.0.1: the Linux zip contains Paperboat.AppImage \
                     (capitalised). Supports the US Paper Mario ROM only; the game runs its own \
                     asset extraction. No macOS build — the Mac release is a DMG.",
                )
                .build(),
            // 8. src/main/registry/ports/dusklight.ts
            port("dusklight", "Dusklight", "TwilitRealm/dusklight")
                .description("A PC port of The Legend of Zelda: Twilight Princess")
                .assets(
                    Some("Dusklight-*win32-x86_64.zip"),
                    Some("Dusklight-*macos-x86_64.zip"),
                    Some("Dusklight-*linux-x86_64.AppImage"),
                )
                .executable(
                    Some("Dusklight.exe"),
                    Some("Dusklight.app"),
                    Some("Dusklight-*linux-x86_64.AppImage"),
                )
                .rom(rom(true, &[".iso", ".rvz"]))
                .preserve_on_update(&[])
                .notes(
                    "Verified against v1.4.1: the Linux release is a plain AppImage (no zip). \
                     GameCube ISOs only; the project publishes no hash list, so ROMs are accepted \
                     by extension and marked unverified. The game keeps its own data outside the \
                     install folder.",
                )
                .build(),
            // 9. src/main/registry/ports/gen1recomp.ts
            port("gen1recomp", "Gen1Recomp", "bryanthaboi/gen1recomp")
                .description("A PC port of Pokémon Red, Blue and Yellow")
                .assets(
                    Some("gen1recomp-*-windows.zip"),
                    Some("gen1recomp-*-macos.zip"),
                    Some("gen1recomp-*-linux.zip"),
                )
                .executable(
                    Some("gen1recomp-win64/gen1recomp.exe"),
                    Some("gen1recomp.app/Contents/MacOS/love"),
                    Some("gen1recomp-x86_64.AppImage"),
                )
                .rom(rom(false, &[".gb", ".gbc"]))
                .preserve_on_update(&[
                    "portable.txt",
                    "save.lua",
                    "save.lua.bak",
                    "options.lua",
                    "data/generated/**",
                    "assets/generated/**",
                    "mods/**",
                ])
                .no_output()
                .mods(PortModsConfig {
                    source: ModSourceConfig::Index {
                        index_url: "https://bryanthaboi.github.io/gen1recomp-mod-index/data/index.json"
                            .to_owned(),
                        fallback_index_url: Some(
                            "https://raw.githubusercontent.com/bryanthaboi/gen1recomp-mod-index/main/site/data/index.json"
                                .to_owned(),
                        ),
                    },
                    layout: ModLayout::FolderPerMod,
                    app_data_folder: Some("pokemon-love2d".to_owned()),
                    portable_marker: Some("portable.txt".to_owned()),
                    mod_file_extensions: None,
                })
                .notes(
                    "Verified against v0.2.25: the Linux zip contains gen1recomp-x86_64.AppImage; \
                     the Windows zip nests the exe in gen1recomp-win64/; the macOS zip contains \
                     gen1recomp.app. The game opens its own launcher, which handles ROM import \
                     (US Red/Blue/Yellow/Gold/Silver/Crystal, SHA-1 verified in-game) and game \
                     settings. Saves and the ROM cache live in the OS app data dir unless \
                     portable.txt is dropped next to the game. It prints nothing to stdout/stderr, \
                     hence no Output button. Windows Defender may flag the exe as a false positive \
                     (official LÖVE runtime).",
                )
                .build(),
            // 10. src/main/registry/ports/banjorecomp.ts
            port("banjorecomp", "Banjo: Recompiled", "BanjoRecomp/BanjoRecomp")
                .description("A PC port of Banjo-Kazooie")
                .assets(
                    Some("BanjoRecompiled-*-Windows.zip"),
                    Some("BanjoRecompiled-*-macOS.zip"),
                    Some("BanjoRecompiled-*-Linux-X64.tar.gz"),
                )
                .executable(
                    Some("BanjoRecompiled.exe"),
                    Some("BanjoRecompiled.app/Contents/MacOS/BanjoRecompiled"),
                    Some("BanjoRecompiled"),
                )
                .rom(rom(false, &[".z64", ".n64"]))
                .preserve_on_update(&["mods/**"])
                .no_output()
                .notes(
                    "Verified against v1.0.2: the Windows and macOS zips extract at the root; the \
                     Linux tar.gz contains a BanjoRecompiled executable. The game asks for the US \
                     1.0 Banjo-Kazooie ROM in its own menu and loads assets from it directly.",
                )
                .build(),
            // 11. src/main/registry/ports/bm64recomp.ts
            port("bm64recomp", "Bomberman 64: Recompiled", "RevoSucks/BM64Recomp")
                .description("A PC port of Bomberman 64")
                .assets(
                    Some("BM64Recompiled-Windows-*.zip"),
                    Some("BM64Recompiled-macOS-*.zip"),
                    Some("BM64Recompiled-Linux-X64-*.zip"),
                )
                .executable(
                    Some("BM64Recompiled.exe"),
                    Some("BM64Recompiled.app/Contents/MacOS/BM64Recompiled"),
                    Some("BM64Recompiled"),
                )
                .rom(rom(false, &[".z64", ".n64"]))
                .preserve_on_update(&["mods/**"])
                .no_output()
                .notes(
                    "Verified against v1.0.0: the Linux and macOS zips nest another archive \
                     inside, which is unpacked automatically. The game asks for the US Bomberman \
                     64 ROM in its own menu.",
                )
                .build(),
            // 12. src/main/registry/ports/bmherorecomp.ts
            port(
                "bmherorecomp",
                "Bomberman Hero: Recompiled",
                "RevoSucks/BMHeroRecomp",
            )
            .description("A PC port of Bomberman Hero")
            .assets(
                Some("BMHeroRecompiled-Windows-*.zip"),
                Some("BMHeroRecompiled-macOS-*.zip"),
                Some("BMHeroRecompiled-Linux-X64-*.zip"),
            )
            .executable(
                Some("BMHeroRecompiled.exe"),
                Some("BMHeroRecompiled.app/Contents/MacOS/BMHeroRecompiled"),
                Some("BMHeroRecompiled"),
            )
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .no_output()
            .notes(
                "Verified against v0.7.1 (a prerelease: Portyoshka falls back to the newest \
                 release when no stable one exists). The Linux and macOS zips nest another \
                 archive inside, which is unpacked automatically. The game asks for the US \
                 Bomberman Hero ROM in its own menu.",
            )
            .build(),
            // 13. src/main/registry/ports/dinorecomp.ts
            port(
                "dinorecomp",
                "Dinosaur Planet: Recompiled",
                "DinosaurPlanetRecomp/dino-recomp",
            )
            .description("A PC port of the Dinosaur Planet prototype")
            .assets(
                Some("DinosaurPlanetRecompiled-*-Windows-x64.zip"),
                None,
                Some("DinosaurPlanetRecompiled-*-Linux-x64.tar.gz"),
            )
            .executable(
                Some("DinosaurPlanetRecompiled.exe"),
                None,
                Some("DinosaurPlanetRecompiled"),
            )
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .no_output()
            .notes(
                "Verified against v0.3.0: the Windows zip and Linux tar.gz extract at the root. \
                 No macOS build is published. The game asks for the December 2000 Dinosaur \
                 Planet prototype ROM in its own menu.",
            )
            .build(),
            // 14. src/main/registry/ports/dk64recomp.ts
            port(
                "dk64recomp",
                "Donkey Kong 64: Recompiled",
                "Rainchus/Donkey-Kong-64-Recompiled",
            )
            .description("A PC port of Donkey Kong 64")
            .assets(
                Some("DK64Recompiled-Windows-Release-*.zip"),
                Some("DK64Recompiled-macOS-ARM64-Release-*.zip"),
                Some("DK64Recompiled-Linux-X64-Release-*.zip"),
            )
            .executable(
                Some("DK64Recompiled.exe"),
                Some("DK64Recompiled.app/Contents/MacOS/DK64Recompiled"),
                Some("DK64Recompiled"),
            )
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .no_output()
            .notes(
                "Verified against 1.0.2: the macOS build is ARM64-only. The Linux and macOS zips \
                 nest another archive inside, which is unpacked automatically. The game asks for \
                 the US Donkey Kong 64 ROM in its own menu.",
            )
            .build(),
            // 15. src/main/registry/ports/perfectdark.ts
            port("perfectdark", "Perfect Dark", "perfect-dark-pc-port/perfect_dark")
                .description("A PC port of Perfect Dark")
                .assets(Some("pd-x86_64-windows.zip"), None, Some("pd-x86_64-linux.tar.gz"))
                .executable(
                    Some("pd-x86_64-windows/pd.x86_64.exe"),
                    None,
                    Some("pd-x86_64-linux/pd.x86_64"),
                )
                .rom(rom_to_file_md5(
                    &[".z64", ".n64"],
                    &[
                        "e03b088b6ac9e0080440efed07c1e40f",
                        "7f4171b0c8d17815be37913f535e4e93",
                    ],
                    "data/pd.ntsc-final.z64",
                ))
                .preserve_on_update(&["**/data/**"])
                .notes(
                    "The release is a rolling CI build under the \"ci-dev-build\" tag, so version \
                     checks only change when the tag itself moves. The NTSC US ROM (v1.1 \
                     recommended, md5 e03b088b...) is copied next to the executable as \
                     data/pd.ntsc-final.z64. No macOS build is shipped (the assets are tar.xz).",
                )
                .build(),
            // 16. src/main/registry/ports/drmario64.ts
            port(
                "drmario64",
                "Dr. Mario 64 Recompiled+",
                "theboy181/drmario64_recomp_plus",
            )
            .description("A PC port of Dr. Mario 64 with enhancements")
            .assets(Some("Dr.Mario.64.Recompiled-*-Windows.zip"), None, None)
            .executable(
                Some("Dr. Mario 64 Recompiled x64-Release/drmario64_recomp.exe"),
                None,
                None,
            )
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .notes(
                "Verified against 1.0.0: Windows-only build; the exe sits in a \"Dr. Mario 64 \
                 Recompiled x64-Release\" folder. The game asks for the US Dr. Mario 64 ROM \
                 itself at runtime.",
            )
            .build(),
            // 17. src/main/registry/ports/extremegrecomp.ts
            port(
                "extremegrecomp",
                "Extreme-G: Recompiled",
                "sonicdcer/ExtremeGRecomp",
            )
            .repo_host(RepoHost::Gitlab)
            .description("A PC port of Extreme-G")
            .assets(
                Some("ExtremeGRecompiled-*-Windows-*"),
                Some("ExtremeGRecompiled-*-macOS-*"),
                Some("ExtremeGRecompiled-*-Linux-X64-*"),
            )
            .executable(
                Some("ExtremeGRecompiled.exe"),
                Some("ExtremeGRecompiled.app/Contents/MacOS/ExtremeGRecompiled"),
                Some("ExtremeGRecompiled"),
            )
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .no_output()
            .notes(
                "Verified against v1.0.0: releases are published on GitLab. The Linux and macOS \
                 zips nest another archive inside, which is unpacked automatically. The game \
                 asks for the US 1.0 Extreme-G ROM in its own menu.",
            )
            .build(),
            // 18. src/main/registry/ports/goemon64recomp.ts
            port(
                "goemon64recomp",
                "Goemon 64: Recompiled",
                "klorfmorf/Goemon64Recomp",
            )
            .description("A PC port of Mystical Ninja Starring Goemon")
            .assets(
                Some("Goemon64Recompiled-Windows-*.zip"),
                Some("Goemon64Recompiled-macOS-*.zip"),
                Some("Goemon64Recompiled-Linux-X64-*.zip"),
            )
            .executable(
                Some("Goemon64Recompiled.exe"),
                Some("Goemon64Recompiled.app/Contents/MacOS/Goemon64Recompiled"),
                Some("Goemon64Recompiled"),
            )
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .no_output()
            .notes(
                "Verified against v0.2.0-dev: the Linux and macOS zips nest another archive \
                 inside, which is unpacked automatically. The game asks for the US Mystical Ninja \
                 Starring Goemon ROM in its own menu.",
            )
            .build(),
            // 19. src/main/registry/ports/harvestmoon64recomp.ts
            port(
                "harvestmoon64recomp",
                "Harvest Moon 64: Recompiled",
                "HarvestMoon64Recomp/HarvestMoon64Recomp",
            )
            .description("A PC port of Harvest Moon 64")
            .assets(
                Some("HarvestMoon64Recompiled-*-Windows.zip"),
                Some("HarvestMoon64Recompiled-*-macOS.zip"),
                Some("HarvestMoon64Recompiled-*-Linux-X64.zip"),
            )
            .executable(
                Some("HarvestMoon64Recompiled.exe"),
                Some("HarvestMoon64Recompiled.app/Contents/MacOS/HarvestMoon64Recompiled"),
                Some("HarvestMoon64Recompiled"),
            )
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .no_output()
            .notes(
                "Verified against v1.2.1: the Linux and macOS zips nest another archive inside, \
                 which is unpacked automatically. The game asks for the US Harvest Moon 64 ROM in \
                 its own menu.",
            )
            .build(),
            // 20. src/main/registry/ports/megaman64recompiled.ts
            port(
                "megaman64recompiled",
                "Mega Man 64: Recompiled",
                "MegaMan64Recomp/MegaMan64Recompiled",
            )
            .description("A PC port of Mega Man 64")
            .assets(
                Some("MegaMan64Recompiled-*-Windows.zip"),
                Some("MegaMan64Recompiled-*-macOS.zip"),
                Some("MegaMan64Recompiled-*-Linux-X64.zip"),
            )
            .executable(
                Some("MegaMan64Recompiled.exe"),
                Some("MegaMan64Recompiled.app/Contents/MacOS/MegaMan64Recompiled"),
                Some("MegaMan64Recompiled"),
            )
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .no_output()
            .notes(
                "Verified against v0.9.1: the Linux and macOS zips nest another archive inside, \
                 which is unpacked automatically. The game asks for the US Mega Man 64 ROM in its \
                 own menu.",
            )
            .build(),
            // 21. src/main/registry/ports/quest64recomp.ts
            port("quest64recomp", "Quest 64: Recompiled", "Rainchus/Quest64-Recomp")
                .description("A PC port of Quest 64")
                .assets(Some("Quest64Recompiled*.zip"), None, None)
                .executable(Some("Quest64Recompiled.exe"), None, None)
                .rom(rom(false, &[".z64", ".n64"]))
                .preserve_on_update(&["mods/**"])
                .notes(
                    "Verified against v0.1: Windows-only build; the release publishes a single \
                     zip without a platform suffix. The game asks for the US Quest 64 ROM in its \
                     own menu.",
                )
                .build(),
            // 22. src/main/registry/ports/snowboardkids2recomp.ts
            port(
                "snowboardkids2recomp",
                "Snowboard Kids 2: Recompiled",
                "cdlewis/snowboardkids2-recomp",
            )
            .description("A PC port of Snowboard Kids 2")
            .assets(
                Some("SnowboardKids2Recompiled-Windows-*.zip"),
                Some("SnowboardKids2Recompiled-macOS-*.zip"),
                Some("SnowboardKids2Recompiled-Linux-X64-*.tar.gz"),
            )
            .executable(
                Some("SnowboardKids2Recompiled.exe"),
                Some("SnowboardKids2Recompiled.app/Contents/MacOS/SnowboardKids2Recompiled"),
                Some("SnowboardKids2Recompiled"),
            )
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .no_output()
            .notes(
                "Verified against v1.0.5: the Linux build is a plain tar.gz, the Windows and \
                 macOS builds are zips. The game asks for the US Snowboard Kids 2 ROM in its own \
                 menu.",
            )
            .build(),
            // 23. src/main/registry/ports/sssvrecomp.ts
            port(
                "sssvrecomp",
                "Space Station Silicon Valley: Recompiled",
                "Cellenseres/SSSV_Recomp",
            )
            .description("A PC port of Space Station Silicon Valley")
            .assets(
                Some("SSSVRecompiled_*_Windows.zip"),
                Some("SSSVRecompiled_*_macOS.zip"),
                Some("SSSVRecompiled_*_Linux.tar.gz"),
            )
            .executable(
                Some("SSSVRecompiled.exe"),
                Some("SSSVRecompiled.app/Contents/MacOS/SSSVRecompiled"),
                Some("SSSVRecompiled"),
            )
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .notes(
                "Verified against v0.2.0: all three platforms publish zips/tar.gz that extract at \
                 the root. The game asks for the US 1.0 Space Station Silicon Valley ROM in its \
                 own menu.",
            )
            .build(),
            // 24. src/main/registry/ports/wcwrecomp.ts
            port(
                "wcwrecomp",
                "WCW vs. nWo World Tour: Recompiled",
                "jessetbh/WCWvsNWOWorldTourRecomp",
            )
            .description("A PC port of WCW vs. nWo World Tour")
            .assets(Some("WCWRecompiled-*-Windows.zip"), None, None)
            .executable(Some("WCWRecompiled.exe"), None, None)
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .notes(
                "Verified against v0.1.2 (prerelease-only project: Portyoshka picks the newest \
                 release when no stable one exists). Windows-only build; the game asks for the US \
                 WCW vs. nWo World Tour ROM itself.",
            )
            .build(),
            // 25. src/main/registry/ports/revengerecomp.ts
            port(
                "revengerecomp",
                "WCW/nWo Revenge: Recompiled",
                "jessetbh/WCWnWoRevengeRecomp",
            )
            .description("A PC port of WCW/nWo Revenge")
            .assets(Some("RevengeRecompiled-*-Windows.zip"), None, None)
            .executable(Some("RevengeRecompiled.exe"), None, None)
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .notes(
                "Verified against v0.1.1 (prerelease-only project: Portyoshka picks the newest \
                 release when no stable one exists). Windows-only build; the game asks for the US \
                 WCW/nWo Revenge ROM itself.",
            )
            .build(),
            // 26. src/main/registry/ports/zelda64recomp.ts
            port(
                "zelda64recomp",
                "Zelda 64: Recompiled",
                "Zelda64Recomp/Zelda64Recomp",
            )
            .description("A PC port of Majora’s Mask")
            .assets(
                Some("Zelda64Recompiled-*-Windows.zip"),
                Some("Zelda64Recompiled-*-macOS.zip"),
                Some("Zelda64Recompiled-*-Linux-X64.zip"),
            )
            .executable(
                Some("Zelda64Recompiled.exe"),
                Some("Zelda64Recompiled.app/Contents/MacOS/Zelda64Recompiled"),
                Some("Zelda64Recompiled"),
            )
            .rom(rom(false, &[".z64", ".n64"]))
            .preserve_on_update(&["mods/**"])
            .no_output()
            .notes(
                "Verified against v1.2.2: the Linux and macOS zips nest another archive inside, \
                 which is unpacked automatically. The game asks for the US Majora’s Mask ROM in \
                 its own menu.",
            )
            .build(),
            // 27. src/main/registry/ports/zeldaalttprecomp.ts
            port(
                "zeldaalttprecomp",
                "The Legend of Zelda: A Link to the Past Recompiled",
                "mstan/ZeldaAlttPSNESRecomp",
            )
            .description("A PC port of The Legend of Zelda: A Link to the Past")
            .assets(
                Some("ZeldaALttPSNESRecomp-windows-x64-v*.zip"),
                None,
                Some("ZeldaALttPSNESRecomp-linux-*-x86_64.AppImage"),
            )
            .executable(
                Some("ZeldaALttPSNESRecomp.exe"),
                None,
                Some("ZeldaALttPSNESRecomp-linux-*-x86_64.AppImage"),
            )
            .rom(rom(false, &[".sfc", ".smc"]))
            .preserve_on_update(&[
                "config.ini",
                "keybinds.ini",
                "rom.cfg",
                "saves/**",
                "mods/**",
                "msu/**",
                "*.sfc",
                "*.smc",
            ])
            .notes(
                "Verified against v0.6.1: Windows includes ZeldaALttPSNESRecomp.exe at the \
                 archive root and Linux publishes a standalone AppImage. The game asks for a US A \
                 Link to the Past ROM (.sfc or .smc), checks it internally, and stores its \
                 launcher settings, ROM cache, saves, mods, and optional MSU-1 music beside the \
                 executable. Both builds emit launcher diagnostics, so the Output button remains \
                 available.",
            )
            .build(),
            // 28. src/main/registry/ports/snap64recomp.ts
            port("snap64recomp", "Pokemon Snap: Recompiled", "JackandBeans/Snap64Recomp")
                .description("A PC port of Pokemon Snap")
                .assets(Some("Snap64Recomp-*-win64.zip"), None, None)
                .executable(Some("**/Snap64Recomp.exe"), None, None)
                .rom(rom_to_file_sha1(
                    &[".z64"],
                    &["edc7c49cc568c045fe48be0d18011c30f393cbaf"],
                    "pokemonsnap.z64",
                ))
                .preserve_on_update(&[
                    "**/pokemonsnap.z64",
                    "**/snapsettings.json",
                    "**/snapsettings.json.bak",
                    "**/saves/**",
                    "**/photos/**",
                    "**/mods/**",
                    "**/mod_config/**",
                    "**/texture_packs/**",
                    "**/stickers/**",
                ])
                .preserve_on_update_relative_to_executable()
                .notes(
                    "Verified against v1.0.0: the Windows ZIP extracts into a versioned folder \
                     containing Snap64Recomp.exe. Portyoshka validates the canonical US ROM SHA-1 \
                     and copies it into that folder as pokemonsnap.z64. The port writes saves, \
                     settings, photos, mods, textures, stickers, and logs beside the executable. \
                     It emits launch diagnostics, so the Output button remains available.",
                )
                .build(),
        ]
    });

    &PORTS
}

pub fn get_port(id: &str) -> Option<&'static PortConfig> {
    ports().iter().find(|port| port.id == id)
}

pub fn is_supported_on_platform(port: &PortConfig, platform: Platform) -> bool {
    port.asset_pattern.get(platform).is_some() && port.executable.get(platform).is_some()
}

pub fn visible_ports_on(platform: Platform) -> Vec<&'static PortConfig> {
    ports()
        .iter()
        .filter(|port| is_supported_on_platform(port, platform))
        .collect()
}

// ---------------------------------------------------------------------------
// Helpers. Each entry above stays a short builder chain; these fill in the
// shared structure of `PortConfig`/`RomSpec`/`PortModsConfig`.
// ---------------------------------------------------------------------------

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

/// `Partial<Record<Platform, string>>` from the TypeScript registry.
fn map(windows: Option<&str>, macos: Option<&str>, linux: Option<&str>) -> PlatformMap {
    PlatformMap {
        windows: windows.map(str::to_owned),
        macos: macos.map(str::to_owned),
        linux: linux.map(str::to_owned),
    }
}

/// ROM spec for ports that accept a ROM by extension and validate it inside
/// their own launcher/menu (empty hash list in the TypeScript registry).
fn rom(required: bool, accepted_extensions: &[&str]) -> RomSpec {
    RomSpec {
        required,
        accepted_extensions: strings(accepted_extensions),
        valid_hashes: ValidHashes::default(),
        handling: RomHandling::NativeWizard,
        filename: None,
        cli_arg: None,
    }
}

/// `native-wizard` ROM spec with a published SHA-1 list.
fn rom_sha1(required: bool, accepted_extensions: &[&str], sha1: &[&str]) -> RomSpec {
    RomSpec {
        valid_hashes: ValidHashes {
            sha1: strings(sha1),
            md5: None,
        },
        ..rom(required, accepted_extensions)
    }
}

/// ROM that Portyoshka must copy next to the executable before launching.
fn rom_to_file(accepted_extensions: &[&str], hashes: ValidHashes, filename: &str) -> RomSpec {
    RomSpec {
        required: true,
        accepted_extensions: strings(accepted_extensions),
        valid_hashes: hashes,
        handling: RomHandling::CopyToExeDir,
        filename: Some(filename.to_owned()),
        cli_arg: None,
    }
}

fn rom_to_file_sha1(accepted_extensions: &[&str], sha1: &[&str], filename: &str) -> RomSpec {
    rom_to_file(
        accepted_extensions,
        ValidHashes {
            sha1: strings(sha1),
            md5: None,
        },
        filename,
    )
}

fn rom_to_file_md5(accepted_extensions: &[&str], md5: &[&str], filename: &str) -> RomSpec {
    rom_to_file(
        accepted_extensions,
        ValidHashes {
            sha1: Vec::new(),
            md5: Some(strings(md5)),
        },
        filename,
    )
}

/// GameBanana mod catalogue with flat `.otr`/`.o2r` files: the shared config of
/// the Ship of Harkinian family ports.
fn gamebanana_mods(game_id: u64) -> PortModsConfig {
    PortModsConfig {
        source: ModSourceConfig::Gamebanana { game_id },
        layout: ModLayout::FlatFiles,
        app_data_folder: None,
        portable_marker: None,
        mod_file_extensions: Some(strings(&[".otr", ".o2r"])),
    }
}

/// Builder that keeps each registry entry compact while preserving every
/// `PortConfig` field. `icon` is derived from the id, which matches every
/// `icon: 'assets/icons/<id>.png'` in the TypeScript configs.
struct PortBuilder(PortConfig);

fn port(id: &str, display_name: &str, repo: &str) -> PortBuilder {
    PortBuilder(PortConfig {
        id: id.to_owned(),
        display_name: display_name.to_owned(),
        repo: repo.to_owned(),
        repo_host: None,
        description: None,
        icon: Some(format!("assets/icons/{id}.png")),
        asset_pattern: PlatformMap::default(),
        executable: PlatformMap::default(),
        rom: rom(false, &[]),
        preserve_on_update: Vec::new(),
        preserve_on_update_relative_to_executable: None,
        notes: None,
        no_output: None,
        mods: None,
    })
}

impl PortBuilder {
    fn description(mut self, description: &str) -> Self {
        self.0.description = Some(description.to_owned());
        self
    }

    fn repo_host(mut self, repo_host: RepoHost) -> Self {
        self.0.repo_host = Some(repo_host);
        self
    }

    fn assets(mut self, windows: Option<&str>, macos: Option<&str>, linux: Option<&str>) -> Self {
        self.0.asset_pattern = map(windows, macos, linux);
        self
    }

    fn executable(
        mut self,
        windows: Option<&str>,
        macos: Option<&str>,
        linux: Option<&str>,
    ) -> Self {
        self.0.executable = map(windows, macos, linux);
        self
    }

    fn rom(mut self, rom: RomSpec) -> Self {
        self.0.rom = rom;
        self
    }

    fn preserve_on_update(mut self, patterns: &[&str]) -> Self {
        self.0.preserve_on_update = strings(patterns);
        self
    }

    fn preserve_on_update_relative_to_executable(mut self) -> Self {
        self.0.preserve_on_update_relative_to_executable = Some(true);
        self
    }

    fn notes(mut self, notes: &str) -> Self {
        self.0.notes = Some(notes.to_owned());
        self
    }

    fn no_output(mut self) -> Self {
        self.0.no_output = Some(true);
        self
    }

    fn mods(mut self, mods: PortModsConfig) -> Self {
        self.0.mods = Some(mods);
        self
    }

    fn build(self) -> PortConfig {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn ids<'a>(ports: &[&'a PortConfig]) -> Vec<&'a str> {
        ports.iter().map(|port| port.id.as_str()).collect()
    }

    #[test]
    fn registry_has_all_ports() {
        assert!(
            ports().len() >= 28,
            "expected at least 28 ports, got {}",
            ports().len()
        );
    }

    #[test]
    fn ports_follow_ts_registry_order() {
        let expected = [
            "shipwright",
            "2ship2harkinian",
            "starship",
            "ghostship",
            "spaghetti-kart",
            "lighthouse",
            "paperboat",
            "dusklight",
            "gen1recomp",
            "banjorecomp",
            "bm64recomp",
            "bmherorecomp",
            "dinorecomp",
            "dk64recomp",
            "perfectdark",
            "drmario64",
            "extremegrecomp",
            "goemon64recomp",
            "harvestmoon64recomp",
            "megaman64recompiled",
            "quest64recomp",
            "snowboardkids2recomp",
            "sssvrecomp",
            "wcwrecomp",
            "revengerecomp",
            "zelda64recomp",
            "zeldaalttprecomp",
            "snap64recomp",
        ];
        let actual: Vec<&str> = ports().iter().map(|port| port.id.as_str()).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn port_ids_are_unique() {
        let mut seen = HashSet::new();
        for port in ports() {
            assert!(
                seen.insert(port.id.as_str()),
                "duplicate port id: {}",
                port.id
            );
        }
    }

    #[test]
    fn every_port_has_a_windows_or_linux_asset_pattern() {
        for port in ports() {
            assert!(
                port.asset_pattern.windows.is_some() || port.asset_pattern.linux.is_some(),
                "{} has neither a windows nor a linux asset pattern",
                port.id
            );
            assert!(
                is_supported_on_platform(port, Platform::Windows)
                    || is_supported_on_platform(port, Platform::Macos)
                    || is_supported_on_platform(port, Platform::Linux),
                "{} is not visible on any platform",
                port.id
            );
        }
    }

    #[test]
    fn every_port_entry_is_complete() {
        for port in ports() {
            assert!(!port.display_name.is_empty(), "{} displayName", port.id);
            assert!(!port.repo.is_empty(), "{} repo", port.id);
            assert!(port.description.is_some(), "{} description", port.id);
            let expected_icon = format!("assets/icons/{}.png", port.id);
            assert_eq!(
                port.icon.as_deref(),
                Some(expected_icon.as_str()),
                "{} icon",
                port.id
            );
            assert!(
                !port.rom.accepted_extensions.is_empty(),
                "{} rom.acceptedExtensions",
                port.id
            );
            assert!(port.notes.is_some(), "{} notes", port.id);
        }
    }

    #[test]
    fn platform_visibility_matches_ts_registry() {
        let windows = ids(&visible_ports_on(Platform::Windows));
        let macos = ids(&visible_ports_on(Platform::Macos));
        let linux = ids(&visible_ports_on(Platform::Linux));

        // Every TS port ships a Windows build; macOS and Linux are partial.
        assert_eq!(windows.len(), ports().len());
        assert_eq!(macos.len(), 18, "macos visible ports: {macos:?}");
        assert_eq!(linux.len(), 23, "linux visible ports: {linux:?}");

        // Registry order is preserved by `visible_ports_on`.
        let all: Vec<&str> = ports().iter().map(|port| port.id.as_str()).collect();
        assert_eq!(windows, all);
    }

    #[test]
    fn platform_support_is_per_port() {
        let drmario = get_port("drmario64").expect("drmario64 port missing");
        assert!(is_supported_on_platform(drmario, Platform::Windows));
        assert!(!is_supported_on_platform(drmario, Platform::Macos));
        assert!(!is_supported_on_platform(drmario, Platform::Linux));

        let starship = get_port("starship").expect("starship port missing");
        assert!(is_supported_on_platform(starship, Platform::Windows));
        assert!(!is_supported_on_platform(starship, Platform::Macos));
        assert!(is_supported_on_platform(starship, Platform::Linux));

        let zelda_alttp = get_port("zeldaalttprecomp").expect("zeldaalttprecomp port missing");
        assert!(is_supported_on_platform(zelda_alttp, Platform::Windows));
        assert!(!is_supported_on_platform(zelda_alttp, Platform::Macos));
        assert!(is_supported_on_platform(zelda_alttp, Platform::Linux));

        assert!(get_port("does-not-exist").is_none());
    }

    #[test]
    fn shipwright_fields_match_ts_registry() {
        let port = get_port("shipwright").expect("shipwright port missing");
        assert_eq!(port.display_name, "Ship of Harkinian");
        assert_eq!(port.repo, "HarbourMasters/Shipwright");
        assert_eq!(port.repo_host, None);
        assert_eq!(
            port.description.as_deref(),
            Some("A PC port of Ocarina of Time")
        );
        assert_eq!(port.icon.as_deref(), Some("assets/icons/shipwright.png"));

        assert_eq!(port.asset_pattern.windows.as_deref(), Some("*Win64*.zip"));
        assert_eq!(port.asset_pattern.macos.as_deref(), Some("*Mac*.zip"));
        assert_eq!(
            port.asset_pattern.linux.as_deref(),
            Some("{SoH-*.appimage,*Linux*.zip}")
        );
        assert_eq!(port.executable.windows.as_deref(), Some("soh.exe"));
        assert_eq!(port.executable.macos.as_deref(), Some("soh.app"));
        assert_eq!(
            port.executable.linux.as_deref(),
            Some("{SoH-*.appimage,soh.appimage}")
        );

        assert!(port.rom.required);
        assert_eq!(port.rom.accepted_extensions, [".z64", ".n64", ".v64"]);
        assert_eq!(port.rom.handling, RomHandling::NativeWizard);
        assert_eq!(port.rom.filename, None);
        assert_eq!(port.rom.cli_arg, None);
        assert_eq!(port.rom.valid_hashes.sha1.len(), 19);
        assert_eq!(
            port.rom.valid_hashes.sha1.first().map(String::as_str),
            Some("328a1f1beba30ce5e178f031662019eb32c5f3b5")
        );
        assert_eq!(
            port.rom.valid_hashes.sha1.last().map(String::as_str),
            Some("dd14e143c4275861fe93ea79d0c02e36ae8c6c2f")
        );
        assert_eq!(port.rom.valid_hashes.md5, None);

        assert_eq!(
            port.preserve_on_update,
            [
                "shipofharkinian.json",
                "shipofharkinian.ini",
                "*.o2r",
                "*.otr",
                "mods/**",
                "Randomizer/**",
            ]
        );
        assert_eq!(port.preserve_on_update_relative_to_executable, None);

        let mods = port.mods.as_ref().expect("shipwright mods missing");
        assert_eq!(mods.layout, ModLayout::FlatFiles);
        match &mods.source {
            ModSourceConfig::Gamebanana { game_id } => assert_eq!(*game_id, 16121),
            other => panic!("unexpected shipwright mod source: {other:?}"),
        }
        assert_eq!(
            mods.mod_file_extensions,
            Some(vec![".otr".to_owned(), ".o2r".to_owned()])
        );
        assert_eq!(mods.app_data_folder, None);
        assert_eq!(mods.portable_marker, None);

        assert_eq!(port.no_output, None);
        assert!(port
            .notes
            .as_deref()
            .is_some_and(|notes| notes.starts_with("Verified against 9.2.3")));
    }

    #[test]
    fn perfectdark_fields_match_ts_registry() {
        let port = get_port("perfectdark").expect("perfectdark port missing");
        assert_eq!(port.display_name, "Perfect Dark");
        assert_eq!(port.repo, "perfect-dark-pc-port/perfect_dark");
        assert_eq!(port.repo_host, None);
        assert_eq!(
            port.asset_pattern.windows.as_deref(),
            Some("pd-x86_64-windows.zip")
        );
        assert_eq!(port.asset_pattern.macos, None);
        assert_eq!(
            port.asset_pattern.linux.as_deref(),
            Some("pd-x86_64-linux.tar.gz")
        );
        assert_eq!(
            port.executable.windows.as_deref(),
            Some("pd-x86_64-windows/pd.x86_64.exe")
        );
        assert_eq!(
            port.executable.linux.as_deref(),
            Some("pd-x86_64-linux/pd.x86_64")
        );

        assert!(port.rom.required);
        assert_eq!(port.rom.accepted_extensions, [".z64", ".n64"]);
        assert_eq!(port.rom.handling, RomHandling::CopyToExeDir);
        assert!(port.rom.valid_hashes.sha1.is_empty());
        assert_eq!(
            port.rom.valid_hashes.md5,
            Some(vec![
                "e03b088b6ac9e0080440efed07c1e40f".to_owned(),
                "7f4171b0c8d17815be37913f535e4e93".to_owned(),
            ])
        );
        assert_eq!(port.rom.filename.as_deref(), Some("data/pd.ntsc-final.z64"));
        assert_eq!(port.rom.cli_arg, None);

        assert_eq!(port.preserve_on_update, ["**/data/**"]);
        assert!(port.mods.is_none());
        assert_eq!(port.no_output, None);
        assert!(port
            .notes
            .as_deref()
            .is_some_and(|notes| notes.contains("ci-dev-build")));

        assert!(!is_supported_on_platform(port, Platform::Macos));
        assert!(is_supported_on_platform(port, Platform::Windows));
        assert!(is_supported_on_platform(port, Platform::Linux));
    }

    #[test]
    fn zeldaalttprecomp_fields_match_ts_registry() {
        let port = get_port("zeldaalttprecomp").expect("zeldaalttprecomp port missing");
        assert_eq!(
            port.display_name,
            "The Legend of Zelda: A Link to the Past Recompiled"
        );
        assert_eq!(port.repo, "mstan/ZeldaAlttPSNESRecomp");
        assert_eq!(
            port.asset_pattern.windows.as_deref(),
            Some("ZeldaALttPSNESRecomp-windows-x64-v*.zip")
        );
        assert_eq!(port.asset_pattern.macos, None);
        assert_eq!(
            port.asset_pattern.linux.as_deref(),
            Some("ZeldaALttPSNESRecomp-linux-*-x86_64.AppImage")
        );
        assert_eq!(
            port.executable.windows.as_deref(),
            Some("ZeldaALttPSNESRecomp.exe")
        );
        assert_eq!(
            port.executable.linux.as_deref(),
            Some("ZeldaALttPSNESRecomp-linux-*-x86_64.AppImage")
        );

        assert!(!port.rom.required);
        assert_eq!(port.rom.accepted_extensions, [".sfc", ".smc"]);
        assert_eq!(port.rom.handling, RomHandling::NativeWizard);
        assert!(port.rom.valid_hashes.sha1.is_empty());
        assert_eq!(port.rom.valid_hashes.md5, None);
        assert_eq!(port.rom.filename, None);

        assert_eq!(port.preserve_on_update.len(), 8);
        for pattern in [
            "config.ini",
            "keybinds.ini",
            "rom.cfg",
            "saves/**",
            "mods/**",
            "msu/**",
            "*.sfc",
            "*.smc",
        ] {
            assert!(
                port.preserve_on_update.iter().any(|item| item == pattern),
                "zeldaalttprecomp preserveOnUpdate is missing {pattern}"
            );
        }

        assert!(port.mods.is_none());
        assert_eq!(port.no_output, None);
        assert!(port
            .notes
            .as_deref()
            .is_some_and(|notes| notes.contains("Output button remains available")));

        assert!(!is_supported_on_platform(port, Platform::Macos));
        assert!(is_supported_on_platform(port, Platform::Windows));
        assert!(is_supported_on_platform(port, Platform::Linux));
    }

    #[test]
    fn only_extremegrecomp_uses_gitlab() {
        let gitlab: Vec<&str> = ports()
            .iter()
            .filter(|port| port.repo_host == Some(RepoHost::Gitlab))
            .map(|port| port.id.as_str())
            .collect();
        assert_eq!(gitlab, ["extremegrecomp"]);
        assert_eq!(
            get_port("extremegrecomp").and_then(|port| port.repo_host),
            Some(RepoHost::Gitlab)
        );
    }

    #[test]
    fn snap64recomp_uses_executable_relative_preserve_patterns() {
        let port = get_port("snap64recomp").expect("snap64recomp port missing");
        assert_eq!(port.preserve_on_update_relative_to_executable, Some(true));
        assert_eq!(
            port.executable.windows.as_deref(),
            Some("**/Snap64Recomp.exe")
        );
        assert_eq!(port.rom.handling, RomHandling::CopyToExeDir);
        assert_eq!(port.rom.filename.as_deref(), Some("pokemonsnap.z64"));
        assert_eq!(
            port.rom.valid_hashes.sha1,
            ["edc7c49cc568c045fe48be0d18011c30f393cbaf"]
        );
        assert_eq!(port.rom.valid_hashes.md5, None);
    }
}

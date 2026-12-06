# Changelog

This file records released versions. Historical entries describe those versions; see the README and `docs/` for the current source's interface.

## [1.11.0](https://github.com/agredyaev/rivet/compare/v1.10.0...v1.11.0) (2026-12-06)


### Features

* **process:** correlate managed processes with MCP sessions ([b8f9cf4](https://github.com/agredyaev/rivet/commit/b8f9cf4890f5e73f2e15d2116c764a49379dcef4))
* **process:** increase retention capacity to 128 slots ([1e733da](https://github.com/agredyaev/rivet/commit/1e733da463c9578a91baff429f27aa45dfbac41f))
* **process:** track originating MCP sessions and update dependencies ([32762b0](https://github.com/agredyaev/rivet/commit/32762b0f4a02a436e5107e30817de73b85327709))


### Bug Fixes

* **runtime:** bound process lifecycle and tunnel admission ([12785eb](https://github.com/agredyaev/rivet/commit/12785eb0293ac298e2d14ec9586fb901e17ab077))
* **security:** confine Git metadata and project context storage ([89b04c5](https://github.com/agredyaev/rivet/commit/89b04c59daeedb85e6bbb6c59a01ecbd38117326))


### Performance Improvements

* **filesystem:** reduce allocations in bounded reads and SHA checks ([67d5bad](https://github.com/agredyaev/rivet/commit/67d5bad02222f72e7f5b29cf619b63f174e087e4))
* **process:** allocate output buffers on demand ([d37c4ad](https://github.com/agredyaev/rivet/commit/d37c4adac5e74804537a1d095e81257a5741f074))

## [1.10.0](https://github.com/agredyaev/rivet/compare/v1.9.0...v1.10.0) (2026-11-16)


### Bug Fixes

* **context:** validate git project root ([1a8f324](https://github.com/agredyaev/rivet/commit/1a8f324dc950af83ef91523502b3ef2745e0621d))
* **context:** validate git project root ([348f062](https://github.com/agredyaev/rivet/commit/348f0622b13dc475d0a59c9e8e34729c01edb66e))

## [1.9.0](https://github.com/agredyaev/rivet/compare/v1.8.0...v1.9.0) (2026-11-16)


### Bug Fixes

* **context:** harden project context edge cases ([03cd253](https://github.com/agredyaev/rivet/commit/03cd253c294a5522f490372b526a492aff549325))
* **context:** harden retention and git discovery ([a53983d](https://github.com/agredyaev/rivet/commit/a53983d7da0a2d428f3ca94fd0138a9fd4cb198f))
* **context:** scope storage to explicit project root ([947cb5d](https://github.com/agredyaev/rivet/commit/947cb5dbfacdb7d03a163d2d47f8384bdd76c522))
* **mcp:** scope context tools per project ([d022e7c](https://github.com/agredyaev/rivet/commit/d022e7c3a8d851445cb217e905f0fd11a6cf7932))

## [1.8.0](https://github.com/agredyaev/rivet/compare/v1.7.0...v1.8.0) (2026-11-16)


### Features

* **context:** add persistent project context ([259618a](https://github.com/agredyaev/rivet/commit/259618a5b13c7e081a0378d05b571a28b8e61229))
* **context:** add persistent project context ([0bf8af3](https://github.com/agredyaev/rivet/commit/0bf8af3e78f4f3f9b4b26cabb34f78d2e3a2e82a))


### Bug Fixes

* **ci:** resolve dependency and clippy failures ([1356c64](https://github.com/agredyaev/rivet/commit/1356c645c26097029e0c9341fd0bd59cd619a78a))
* **mcp:** make tool instructions explicit ([fa4b300](https://github.com/agredyaev/rivet/commit/fa4b30055b64b916f7b7861fc4c44c9ba5929384))


### Performance Improvements

* **mcp:** increase command batch capacity ([d12d35b](https://github.com/agredyaev/rivet/commit/d12d35b84c69f3e1712e11358a3e383592d0e392))

## [1.7.0](https://github.com/agredyaev/rivet/compare/v1.6.0...v1.7.0) (2026-11-05)


### Bug Fixes

* **ci:** avoid constrained macOS arm64 runners ([2981b8e](https://github.com/agredyaev/rivet/commit/2981b8e800efd11ed8bc7a68920629073cfe83cf))
* **ci:** remove macOS test races ([1e6999c](https://github.com/agredyaev/rivet/commit/1e6999c679e03f896a77d327090c4ba84b7a84df))
* **ci:** track Intel macOS job ([45844bd](https://github.com/agredyaev/rivet/commit/45844bd7b999b81d6873e20862256f2edb4384c5))
* **ci:** use Intel macOS runner ([b2841f9](https://github.com/agredyaev/rivet/commit/b2841f950deeecb7176d55e77cabbde60dbf729a))
* **sandbox:** tolerate concurrent Cargo cache setup ([b15c1ce](https://github.com/agredyaev/rivet/commit/b15c1ce1649049380a2849b98f301862d3ff2d03))
* **tunnel:** keep poller alive and expose diagnostics ([ced5450](https://github.com/agredyaev/rivet/commit/ced545089936050a70482848c8ab2589a93933ed))
* **tunnel:** keep polling through recoverable failures ([150fdb1](https://github.com/agredyaev/rivet/commit/150fdb11dc6af3fa5bc85265b78c590532bc6b7b))

## [1.6.0](https://github.com/agredyaev/rivet/compare/v1.5.0...v1.6.0) (2026-11-05)


### Bug Fixes

* **ci:** require both release lockfiles ([c4b1151](https://github.com/agredyaev/rivet/commit/c4b11513ecd848ada1891b1c3bfb5e2e256102f4))
* **ci:** track pinned Linux job ([ddf1faf](https://github.com/agredyaev/rivet/commit/ddf1fafccd1e3edc40277d26dee0b477bbef1ea4))
* **release:** bind releases to tested main ([5756788](https://github.com/agredyaev/rivet/commit/57567882c57fea4e5d5290090ccb7c6ac61b4543))
* **release:** enforce fuzz lock version invariants ([d657099](https://github.com/agredyaev/rivet/commit/d657099d87832ad75007357d333856e09598bf39))
* **release:** harden version-only releases ([83567b0](https://github.com/agredyaev/rivet/commit/83567b003b5b4c3f517b1586f645a89e0ed7cef1))
* **release:** sync fuzz lockfile ([cc05fff](https://github.com/agredyaev/rivet/commit/cc05fff55f14f3ff43b2afd8485f1c1810fc958f))
* **release:** target local fuzz package ([3ae06dd](https://github.com/agredyaev/rivet/commit/3ae06ddfbee92006f6d672993619930ee567c7ca))
* **release:** update fuzz lock version ([de23c08](https://github.com/agredyaev/rivet/commit/de23c08245ed14dd12daaf51489ac2153ee69874))

## [1.5.0](https://github.com/agredyaev/rivet/compare/v1.4.0...v1.5.0) (2026-11-05)


### Bug Fixes

* **ci:** stabilize Linux checks ([70a25f1](https://github.com/agredyaev/rivet/commit/70a25f16ccf7179f97437a464b80d7c84ffecfb6))
* **ci:** stabilize Linux checks ([1ba4b9c](https://github.com/agredyaev/rivet/commit/1ba4b9cbaa6a30ee25eec7e63ba783c1d8e7a54c))
* **ci:** sync fuzz lockfile ([9f693be](https://github.com/agredyaev/rivet/commit/9f693becbe6fb842ac39dec46ca67fba937fe32e))
* **tunnel:** recover interrupted poll bodies ([1e09609](https://github.com/agredyaev/rivet/commit/1e0960953690787e9751f646f5f71d5a020baa5b))
* **tunnel:** recover interrupted poll bodies ([ff7a03e](https://github.com/agredyaev/rivet/commit/ff7a03e1d098d00f6fa7bb768da36e6af748f207))

## [1.4.0](https://github.com/agredyaev/rivet/compare/v1.3.0...v1.4.0) (2026-10-26)


### Bug Fixes

* grant macos AF_UNIX command path access ([eaf2010](https://github.com/agredyaev/rivet/commit/eaf201082fbcf7b109de176653bde61ee5ce3bb4))
* grant macOS AF_UNIX command path access ([661abaf](https://github.com/agredyaev/rivet/commit/661abafa03e926f0e237803773ed62d0a4f3649d))

## [1.3.0](https://github.com/agredyaev/rivet/compare/v1.2.0...v1.3.0) (2026-10-26)


### Bug Fixes

* update fuzz targets for borrowed tunnel wire ([6984b5e](https://github.com/agredyaev/rivet/commit/6984b5e4b8f009912b36211c4afe9b2ecf21a7a8))


### Refactoring

* enforce pointerless data-oriented runtime ([fbc159a](https://github.com/agredyaev/rivet/commit/fbc159a5b8934ad75a12362b7e8ca4ccc5a2378f))
* enforce pointerless data-oriented runtime ([e1606d9](https://github.com/agredyaev/rivet/commit/e1606d96d50d3463a26e96b70d4418a0e6c3022e))

## [1.2.0](https://github.com/agredyaev/rivet/compare/v1.1.0...v1.2.0) (2026-10-26)


### Features

* allow explicit child command paths ([7027c36](https://github.com/agredyaev/rivet/commit/7027c36fefd806634b8d3bbd1c1666a69fb96877))
* allow explicit child command paths ([ff6ba9e](https://github.com/agredyaev/rivet/commit/ff6ba9e02125b64ebfe110815cbdca846654f14e))


### Bug Fixes

* sync fuzz lockfile ([f9fbbbf](https://github.com/agredyaev/rivet/commit/f9fbbbf1bb19bb76d66a06a551b476a768e12ba0))
* update tokio and rustls-webpki ([abf82c5](https://github.com/agredyaev/rivet/commit/abf82c5ea66778d00bd1ee9e3397c7294c0c4a54))

## [1.1.0](https://github.com/agredyaev/rivet/compare/v1.0.0...v1.1.0) (2026-10-16)


### ⚠ BREAKING CHANGES

* collapse Rivet to a single sandboxed session

### Bug Fixes

* sync fuzz lockfile with package version ([326368c](https://github.com/agredyaev/rivet/commit/326368c877265ae5493631fa845241d98a5d168c))
* sync fuzz rustls lockfile ([1538b3c](https://github.com/agredyaev/rivet/commit/1538b3c44d7876c926f602ded0faeedbde523533))
* update rustls past current advisories ([27d192a](https://github.com/agredyaev/rivet/commit/27d192aa935d8682a9720c06d28c2ba4399c8423))
* use canonical workspace paths in macOS tests ([ae23c0c](https://github.com/agredyaev/rivet/commit/ae23c0cec89892b15b62e8b531fc3cad8ccb5b2b))


### Refactoring

* collapse Rivet to a single sandboxed session ([d5506fc](https://github.com/agredyaev/rivet/commit/d5506fcb681c2c585b5281a4e74b9820dbbd804b))
* remove derived runtime policy state ([60a8da5](https://github.com/agredyaev/rivet/commit/60a8da5207e554ebc41a1fdfd68e418f2292024e))

## [1.0.0](https://github.com/agredyaev/rivet/compare/v0.3.0...v1.0.0) (2026-10-12)


### ⚠ BREAKING CHANGES

* Rivet no longer loads rivet.toml or supports --config and config-check. Roots and command permissions are supplied through CLI options.

### Bug Fixes

* correct CLI scope display and terminal cancellation ([252f6d8](https://github.com/agredyaev/rivet/commit/252f6d89d3341af0e7ae7e928495038a3ecfe331))
* remove TOML startup configuration ([b97d1cc](https://github.com/agredyaev/rivet/commit/b97d1cc318942ff1eb1458c6300cc96d17482e64))

## [0.3.0](https://github.com/agredyaev/rivet/compare/v0.2.12...v0.3.0) (2026-10-12)


### Features

* native secure tunnel runtime and release hardening ([a2619b5](https://github.com/agredyaev/rivet/commit/a2619b537e7d28326fd17c510997fe73380ee57b))
* native secure tunnel sandbox and regression gates ([4678ef2](https://github.com/agredyaev/rivet/commit/4678ef27a72b00808acbbab6c1991e44ce94e7b0))
* **runtime:** harden agent guidance and release validation ([8c63cab](https://github.com/agredyaev/rivet/commit/8c63cabd1d1cc0dd1a477059a5ff1530756763bc))


### Bug Fixes

* allow macOS Xcode selector inside sandbox ([831a376](https://github.com/agredyaev/rivet/commit/831a37678eeb5eda0d7c11fdd930ea10c8f9ffcb))
* bound default inline output to configured limit ([25bcc48](https://github.com/agredyaev/rivet/commit/25bcc48e7d8245bf5f9b54b75bb8a7a58c5492d5))
* isolate Linux networking with seccomp ([d013909](https://github.com/agredyaev/rivet/commit/d013909dbb41550df674004ff09610eee5b65f85))
* load Ubuntu bubblewrap AppArmor profile ([5966800](https://github.com/agredyaev/rivet/commit/59668002b7d1914f36908f7798f3faaf03a1128e))


### Performance Improvements

* collapse command round trips ([6fe0fca](https://github.com/agredyaev/rivet/commit/6fe0fcad7a64bed3028c587c951716145024e17c))
* keep batch execution dependency-free ([1f2d26e](https://github.com/agredyaev/rivet/commit/1f2d26e11a6379eb9d252f1aeb970fc343eaab7b))
* wait for fast commands and process activity ([dc2e769](https://github.com/agredyaev/rivet/commit/dc2e769ce76e78c72ce3243588d0c070ef65aa23))


### Refactoring

* keep process wait bound internal ([33f0081](https://github.com/agredyaev/rivet/commit/33f0081294536a06e07a0f65a740750ca9f333ae))
* make command wait bounds explicit ([cb184c4](https://github.com/agredyaev/rivet/commit/cb184c4ce25211a74d46f4837cc3a608e2119739))
* simplify process wait call ([e30534c](https://github.com/agredyaev/rivet/commit/e30534c1859005e10f62c0e6ae1f4ba360f35654))

## [0.2.12](https://github.com/agredyaev/rivet/compare/v0.2.11...v0.2.12) (2026-10-05)


### Bug Fixes

* make command execution mode explicit ([c3038f3](https://github.com/agredyaev/rivet/commit/c3038f335c0d7081ea7afb413e5ec29c0c653000))
* make command execution mode explicit ([eb0282e](https://github.com/agredyaev/rivet/commit/eb0282e384456ac0fa10477aa8d4e173e4133d2b))

## [0.2.11](https://github.com/agredyaev/rivet/compare/v0.2.10...v0.2.11) (2026-10-04)


### Bug Fixes

* **ci:** gate unix-only Duration import ([1bfc5bc](https://github.com/agredyaev/rivet/commit/1bfc5bc0431e592d60be2ee1779209c0b8a98211))
* **ci:** restore valid workflow execution ([06bddd6](https://github.com/agredyaev/rivet/commit/06bddd63719bbde3934aa050674e985cfa4615f5))
* detach long run_command executions ([b0f5224](https://github.com/agredyaev/rivet/commit/b0f522443b83d3fd3e62845ab37e823946343b46))
* detach long run_command executions ([5e98690](https://github.com/agredyaev/rivet/commit/5e986904c95e6903fc5bf98a7d5e1e086b195b77))
* detach long run_command executions ([f3b46be](https://github.com/agredyaev/rivet/commit/f3b46be21ab8dbea44e0f76a7389246eb4e4f4ae))
* detach long run_command executions ([d7949a4](https://github.com/agredyaev/rivet/commit/d7949a4d95849a15350ab98a7fd6065f261eac8e))
* detach long run_command executions ([7623c0c](https://github.com/agredyaev/rivet/commit/7623c0cebdebc4e28d318306f477b71ab125a84f))
* preserve background capacity with foreground burst ([0da5cb5](https://github.com/agredyaev/rivet/commit/0da5cb528249ff33e883e1fc8707efbe9cdd63fc))
* report gaps when ready retention is empty ([6b8935f](https://github.com/agredyaev/rivet/commit/6b8935fbc12cad5e9356ba4f44f5c1663085ab69))
* separate process capacity from retained state ([2bb4c90](https://github.com/agredyaev/rivet/commit/2bb4c9053ed17236d131dbb3af3f4ec972ca18a6))
* separate process capacity from retained state ([40493ed](https://github.com/agredyaev/rivet/commit/40493eddd59dbca3c9a62c13054ac4b1cdef52cc))
* separate process capacity from retained state ([5503114](https://github.com/agredyaev/rivet/commit/5503114076fd8712e0421393c84a2f033bc3fa6e))
* separate process capacity from retained state ([31668f7](https://github.com/agredyaev/rivet/commit/31668f76c7c6a236bd5ca7a0d5e7913be15041a3))
* separate process capacity from retained state ([463c8f3](https://github.com/agredyaev/rivet/commit/463c8f3b511a27802ab6fe31de6ec46730d9f153))
* separate process capacity from retained state ([1767c5c](https://github.com/agredyaev/rivet/commit/1767c5ccbed27ebc6188c3a5146db429703e5388))
* separate process capacity from retained state ([7fc6eb6](https://github.com/agredyaev/rivet/commit/7fc6eb64c22d46922a1f7a2805568ad9b0d71b34))
* separate process capacity from retained state ([9400071](https://github.com/agredyaev/rivet/commit/940007156f296aaa5f533850ec50270b4a436a4c))


### Performance Improvements

* return bounded ready output in one MCP response ([ed7750c](https://github.com/agredyaev/rivet/commit/ed7750c5296a98a6ca269d5d88e6d99778add9db))


### Refactoring

* queue process completions without foreground waiting ([6fc1632](https://github.com/agredyaev/rivet/commit/6fc16328c34bf65bf7066a659733373e64bd4d9e))

## [0.2.10](https://github.com/agredyaev/rivet/compare/v0.2.9...v0.2.10) (2026-10-03)


### Bug Fixes

* preserve PowerShell regex during installer update ([30d503d](https://github.com/agredyaev/rivet/commit/30d503d210ec7a7a9bf3dec66ae5d6fda7067d60))
* refuse stale GitHub releases during install ([3bb52dd](https://github.com/agredyaev/rivet/commit/3bb52dd8e8859c66f1ff0ea8e3ffd45d23828e43))
* refuse stale GitHub releases during install ([ffa0d3a](https://github.com/agredyaev/rivet/commit/ffa0d3ab843a7369a70ce31f9ed9b57c28e0bc4c))
* repair PowerShell installer release selection ([bbe0bb3](https://github.com/agredyaev/rivet/commit/bbe0bb3b11f10caf7fe26e33a63c399cb0f0d3e3))

## [0.2.9](https://github.com/agredyaev/rivet/compare/v0.2.8...v0.2.9) (2026-10-03)


### Bug Fixes

* bound tunnel setup steps and expose progress ([a2ac674](https://github.com/agredyaev/rivet/commit/a2ac674a076c39864e1e1d0c64819c281ba9f212))

## [0.2.8](https://github.com/agredyaev/rivet/compare/v0.2.7...v0.2.8) (2026-10-03)


### Bug Fixes

* show tunnel id input during session setup ([667fbe4](https://github.com/agredyaev/rivet/commit/667fbe4600111be87667b39621a3dec8433b533d))

## [0.2.7](https://github.com/agredyaev/rivet/compare/v0.2.6...v0.2.7) (2026-10-03)


### Refactoring

* simplify session setup and release publishing ([ffcf66c](https://github.com/agredyaev/rivet/commit/ffcf66c9000e3a0763e55b48bce2bc086b404fd8))

## [0.2.6](https://github.com/agredyaev/rivet/compare/v0.2.5...v0.2.6) (2026-10-03)


### Bug Fixes

* **cli:** add config-independent help and validate installers ([b731c31](https://github.com/agredyaev/rivet/commit/b731c31b3a115b62169d963ad0d1679f1fd6a047))
* **commands:** preserve cargo shim name ([5624a46](https://github.com/agredyaev/rivet/commit/5624a46cba6647ce8b9d32f46fca56a3e1934702))
* **test:** use portable help test path ([f461892](https://github.com/agredyaev/rivet/commit/f461892a66d898be65e2a5e7c6fa5ef3e0722057))

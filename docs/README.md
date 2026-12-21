# YAQMC documentation

> [简体中文](zh-CN/README.md) | **English**

This directory contains the public user, tester, contributor, and release documentation for YAQMC.

## Users

- Getting started: [data locations, upgrades, and uninstall](data-locations.md),
  [app updates](app-updates.md), [appearance](appearance.md), [Linux runtime](linux.md), and
  [macOS](macos.md). The native Android client lives in
  [YAQMC-Android](https://github.com/YAQMC/YAQMC-Android)
- Browsing and accounts: [authentication](authentication.md), [account library](account-library.md),
  [membership](account-membership.md), [home recommendations](home-recommendations.md), and
  [Discover](discover.md)
- Listening: [playback](playback.md), [progressive streaming](streaming.md),
  [audio quality](audio-quality.md), [listening statistics](listening-statistics.md),
  [cross-device playback](cross-device-playback.md), [song comments and danmaku](song-comments.md), and
  [artwork](artwork.md)
- Lyrics: [lyrics](lyrics.md), [desktop surfaces](lyrics-surfaces.md),
  [presets](lyrics-presets.md), and [composer](lyrics-composer.md)
- Help: [Issue reporting](issue-reporting.md), [diagnostics](diagnostics.md), and
  [security & privacy](security.md). User support and plugin discussion are available in the
  [YAQMC Discord community](https://discord.gg/HJbqa3Rdn9)

## Contributors

- Start with the [feature roadmap](roadmap.md), [development](development.md), [architecture](architecture.md),
  [design system](design-system.md), and [internationalization](i18n.md)
- Core boundaries: [provider contract](provider-contract.md), [QQ Music provider](qqmusic-provider.md),
  [entitlement](entitlement.md), [caching](caching.md), and [platform integration](platform-integration.md)
- Interoperability: [QQ Music artwork](qqmusic-artwork.md),
  [official-client evidence](qqmusic-official-interoperability.md), and [external URI security](deep-link.md)
- Integrations: [local API](local-api.md) with its [OpenAPI 3.1 schema](local-api.openapi.yaml)

## Plugin authors

- [Platform](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-platform.md), [manifest](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-manifest.md), [Provider Component API](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/provider-component-api.md),
  [security](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-security.md), and [development](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-development.md)
- [Example plugins](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-examples.md), [style API](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-style-api.md), and
  [scene API](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-scene-api.md)
- [Plugins page and plugin store](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-store.md)
- [Plugin pages and layouts](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-pages-api.md) and [lyrics toolbar buttons](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-lyrics-api.md)

## Testing and release

- [CI, caches, and artifacts](ci.md), [logging](logging.md), and [Linux graphics](linux-graphics.md)
- [Windows acceptance](windows-acceptance.md) and [Linux acceptance](linux-acceptance.md); Android device
  acceptance lives in [YAQMC-Android](https://github.com/YAQMC/YAQMC-Android)
- [Release and compliance records](release/README.md)

Acceptance records distinguish deterministic checks from real-account and real-device evidence. A pending gate must
not be described as verified without the evidence required by its acceptance record.

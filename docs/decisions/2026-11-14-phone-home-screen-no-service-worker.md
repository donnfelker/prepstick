# Phone home screen icon: web app manifest, no service worker

- Date: 2026-11-14
- Status: accepted

## Decision

The UI ships `manifest.webmanifest` (name "Prep Stick", `start_url` and `scope` `/`, `display: standalone`, theme `#1f6f5c`) with PNG icons at 192 and 512 px (the 512 one also as `maskable`), an SVG icon, and `apple-touch-icon.png` (180 px). The icons are drawn from `ui/public/icon.svg` with `rsvg-convert`. `index.html` links the manifest with `crossorigin="use-credentials"` so the fetch carries the session cookie on the computer; on the LAN listener the manifest and icons are static files and load before pairing.

There is no service worker. Nothing is cached on the phone: no chats, no library pages, no app shell. When the computer is off or phone access is off, the home screen icon opens a page that cannot load.

## Why

The plan asks for an installable icon without caching chats. A service worker also needs a secure context, which `http://<LAN IP>` is not, so it would not register on the phone anyway.

What this means on phones, over plain HTTP:

- iPhone (Safari, Share, Add to Home Screen): the icon opens Prep Stick full screen. iOS keeps a separate cookie jar for home screen apps, so the phone may need to pair once more inside the home screen app (it shows the pairing screen; a new code from the computer works).
- Android (Chrome, menu, Add to Home screen): Chrome makes a plain shortcut rather than an installed app, because installing needs a secure context. It opens in a Chrome tab with the same cookie as the browser, so no second pairing.
- The icon keeps working across sessions while the computer gets the same address and port 47474 is free (`2026-11-14-phone-access-lan-exception.md`). On a new network or address, scan the new QR code.

Alternatives that lost:

- A service worker caching the app shell for a nicer offline screen. Not possible without a secure context, and it would leave Prep Stick files on the phone.
- A native app. Out of scope (a business decision in the plan).

# Pairing QR code: drawn by the server with the `qrcode` crate as SVG

- Date: 2026-11-14
- Status: accepted

## Decision

`GET /api/lan` returns `pairing.qr_svg`, an SVG QR code of the pairing URL made by the Rust `qrcode` crate 0.14 (MIT OR Apache-2.0) with default features off and only `svg` on, so no image crates come in. Error correction level M, at least 240 px, quiet zone on, black on white. The UI shows it as an `<img>` with a `data:image/svg+xml` URL, which the existing CSP (`img-src 'self' data: blob:`) allows. The 6-digit code is shown next to it in large type.

The computer's Settings page shows the panel only to the computer. A banner at the top of every page says "Phone access is on at <url>" while it is on, with a link to the panel. A phone hides the Quit menu item, the model switcher, and every setting, and says those are on the computer.

## Why

Making the QR code on the server keeps the UI bundle the same size and needs no new npm package. The crate has no dependencies with the features used, is pure Rust, and passes `cargo deny`. An `<img>` with a data URL cannot run script, unlike inserting SVG markup into the page, so a bug in the SVG output cannot become an injection.

Alternatives that lost:

- A JS QR library from npm (for example `qrcode-generator`, MIT). Works, but adds to the UI bundle for something the server can do in a few lines.
- The `qrcode` crate with its default `image` feature, to send a PNG. Pulls in the `image` crate for no gain.
- Showing only the URL and code. Typing an IP address and port on a phone is slow and error prone.

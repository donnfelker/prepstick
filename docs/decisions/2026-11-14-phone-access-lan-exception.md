# Phone access over Wi-Fi: an exception to loopback only

- Date: 2026-11-14
- Status: accepted

## Decision

Prep Stick may listen on the local network, as a recorded exception to the rule that servers bind `127.0.0.1` only. The exception has these limits:

1. **Off by default, off at every launch.** "Phone access" is turned on from Settings on the computer running Prep Stick, and only for that session. It is never saved to `data/settings.json`. Quitting, a crash, or pulling the stick turns it off; the next launch starts with it off.
2. **Turned on and off at run time, in process.** The app server starts a second listener when the user turns phone access on and stops it when they turn it off. The launcher does not change, and the loopback listener (random port, session token, Host and Origin checks) stays exactly as it is.
3. **One private IPv4 address, a separate port.** The LAN listener binds one address the computer has on a private network (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), never `0.0.0.0`, never a public address, never IPv6, never the `100.64.0.0/10` range VPNs such as Tailscale use. When the computer has several, the user picks one; the default is the first `192.168.x.x`, then `10.x.x.x`, then `172.16-31.x.x`. The port is 47474 when it is free, so a phone's home screen icon keeps working from one session to the next on the same network; when it is taken, a random free port.
4. **Pairing required.** Every request on the LAN listener needs a device token from pairing (see `2026-11-14-phone-pairing-and-device-tokens.md`), except the static UI files and the pairing call itself. The loopback session token is never accepted there.
5. **LAN clients cannot reach admin routes.** The LAN listener has an allow list; anything not on it is `403` (see `2026-11-14-lan-allow-list.md`).
6. **Plain HTTP.** No TLS crates, as before. Traffic on the Wi-Fi is not encrypted. The Settings text says so: anyone on the same Wi-Fi who can capture traffic can read chats sent from the phone. This is the main cost of the exception and the reason it stays opt-in per session.
7. **Still no outbound connections.** The LAN listener only answers; nothing new connects out.

## Why

People in an emergency share one laptop and several phones. A phone over the house or hotspot Wi-Fi lets a second person search the library and ask questions while the laptop stays on a table. Competitors (Docket, Dracher) offer this.

Why off at every launch: a stick moves between computers and networks. Remembering "on" would open a listener on a coffee shop or shelter Wi-Fi the next time someone plugs it in, without them choosing it. Turning it on takes one click and the pairing screen is right there, so the cost of asking each session is low.

Why a second listener and not binding the existing one to the LAN: the loopback app keeps its random port and its checks, and every LAN rule lives in one place (the LAN guard). A bug in the LAN rules cannot weaken the loopback path.

Why a fixed preferred port: the QR code carries the URL, so a random port would work for the first visit, but the phone's home screen icon (Workstream C5) stores the URL. With a fixed port and a DHCP lease that usually keeps the same address, the icon keeps working.

Alternatives that lost:

- Remember the setting across launches. Rejected for the reason above.
- A launcher flag (`--lan`). Users double-click; they do not pass flags. A flag also needs a relaunch.
- Bind `0.0.0.0`. It would also listen on public, VPN and Thunderbolt bridge interfaces the user did not pick.
- Ship TLS with a self-signed certificate. It needs a TLS crate (banned), and phones show a full-page warning for self-signed certificates, which teaches users to click through warnings. It would bring camera, microphone and GPS (secure context), but the plan already routes photos and audio through file inputs.

## Follow-up

- The firewall prompts on Windows and macOS are described in `packaging/README.txt`.
- The real-phone test is in `docs/needs-donn.md`.

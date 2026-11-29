# Phase 8 report — LAN multiplayer (optional, off by default)

Status: **done and verified** (Rust 67 tests passed / 2 ignored, incl. 4 LAN tests; UI 10 tests; `npm run build` clean; two app windows played a timed game over the network with no console errors).

Rule note: CLAUDE.md forbids "networking beyond an opt-in update check". Your direct "Yes, Phase 8" overrode it for this feature, as the roadmap asked. The feature is still opt-in and off by default.

## What landed

| piece | where |
|---|---|
| LAN core | `src-tauri/src/lan.rs` (new). One TCP connection between two computers, one JSON message per line (`hello`, `start`, `move`, `clock`, `resign`, `timeout`, `bye`; at most 64 KB per line) |
| Local-only | Only IP literals (no host names, so no DNS lookup) in private, loopback or link-local ranges (192.168.x, 10.x, 172.16–31.x, 127.x, 169.254.x, fe80::, fc00::). The host drops any other peer. Nothing listens until you turn LAN on *and* press "Create game" |
| Opt-in | Setting `lanEnabled` (default absent = off). The core refuses `lan_host` / `lan_join` while it is off, and turning it off closes any game or open port |
| Rules on both sides | Both computers replay every move through their own rules core. An illegal, out-of-turn or out-of-sync message stops the game and tells the other side. The guest checks that the board's starting position matches the host's (different mod versions are refused) |
| Clocks | The **host's clock is the authority**. It charges both players, adds increment/delay, and sends the guest the exact times after every move (`Clock::sync`). It adjudicates the flag by waiting in `read` exactly until the running clock would fall (no polling loop). Game-ending events (`resign`, `timeout`) carry the ply they happened at, so a move still travelling when the game ended is dropped on both sides |
| Game flow | Remote seat (`Seat.remote` = the opponent's name). You can't move for the other side, even in God mode. Pre-moves work while the other player thinks. Resign is always for your own side. Only the host starts a rematch, and colours swap. Leaving (or starting any other game, puzzle or trainer) tells the other side. A dropped game stays on the board to study, with no clock, and isn't saved as a finished game |
| Fair play | During a running LAN game the core refuses engine analysis and teacher notes; the UI also turns off the hint button and hides the opening explorer, and says why. Everything comes back when the game ends |
| UI | `ui/lan.tsx` (new): "Red local (opcional)" in the rail. It has a plain explanation, the on/off switch, your name, and **Host** (board, colour, time control, port, then it shows your LAN address) or **Join** (type the host's address). It also shows connected / waiting / error status. `App.tsx`: live updates via the `lan-view` / `lan` events, remote seat label "Ana · red local", status "Juega Ana…" |
| Commands | `lan_status`, `lan_host`, `lan_join`, `lan_leave` (`app.rs`, registered in `lib.rs`) |
| Strings | `rail.lan`, `drawer.lan.*`, `lan.*`, `status.waitingFor` and 20 `error.*` keys, in English and Spanish |

## Definition of done — verified

**Rust tests (`lan.rs`), real sockets on 127.0.0.1:**
- `two_instances_play_a_game_and_a_rematch`: two full app cores connect and play a 7-move mate. Both agree on the result. The guest can't move for White, even with God mode. Only the host can start the rematch, and the colours swap. When the guest leaves, the host is told, and its game becomes local with no clock.
- `host_clock_rules_both_sides_and_flags_on_time` (1.5 s + 0.1 s):
  - the guest's clock adopts the host's charge for its move (they agree within 30 ms);
  - White never moves again, so the host's flag timer ends the game "on time" on **both** computers with the same result.
- `a_bad_peer_is_disconnected_and_nothing_changes`: a hand-written peer sends a move out of turn. It gets `bye`, the host reports "out of sync", and no move is applied.
- `lan_is_off_by_default_and_local_only`:
  - host and join are refused while LAN is off;
  - `8.8.8.8`, `1.1.1.1`, `example.com`, `chess.local` and a public IPv6 address are refused; local addresses are accepted;
  - the UI can't create a remote seat.

**Live, two app windows on this PC** (each with its own WebView profile, driven over CDP). They connect through the PC's real LAN address, not loopback:
1. LAN drawer with the switch **off**: "nada escucha en la red". Screenshot: `docs/screenshots/p8-off.png`.
2. Window A turned it on and hosted Standard 3+2 as White. It showed "Esperando al otro jugador… **192.168.0.102:47800**". Screenshot: `p8-hosting.png`.
3. Window B joined that address. B showed "Conectado con Ana · Juegas con Negras"; A showed "Conectado con Luis · Juegas con Blancas · Eres el anfitrión".
4. Moves were played by clicking the board in each window: e4 e5 Nf3 Nc6. B's attempt to move first was refused ("it is your opponent's turn").
   - **Clocks after 4 moves:** A `[179 906, 180 121]` ms, B `[179 904, 180 121]` ms. Black is identical, and White, which was running, differs by 2 ms.
   - Both windows showed 3:00 / 3:01.
   - Engine analysis was refused in A, and B showed the "no help" notice.
   - Screenshots: `p8-host.png`, `p8-guest.png`.
5. B resigned with the button, and both windows show "Black resigned".
6. B's rematch request was refused. A's rematch swapped colours, B played d4 as White, and A received it.
7. B left. A got the toast "El otro jugador salió de la partida", and its game became local and studyable. Screenshot: `p8-left.png`.
8. No console errors or exceptions in either window. LAN was switched back **off** at the end.

## Licenses / data added

None. The LAN code uses only the Rust standard library (TCP/UDP sockets) and existing crates.

## Honest limits / open decisions

1. **Tested on one PC, not two physical computers.** Both windows ran here and talked through the real LAN interface (192.168.0.102). The code path is the same for two computers, but your router and Windows Firewall were not exercised between two machines.
2. **Windows Firewall:** the first time you host, Windows may ask whether ChessForge may use the network. Allow *private networks* only. During my test that prompt may have appeared on your screen; I did not click it.
3. **No automatic discovery:** the guest types the host's address (shown on the host's screen). Finding the host automatically would need a broadcast; I left it out to keep the network footprint minimal.
4. **Not encrypted, no password:** while you are hosting, the first ChessForge on your local network to connect becomes your opponent (one guest only). It is a casual-play feature for a home or school network.
5. **Clock fairness:** the host times both players, so each move's network delay (a few ms on a LAN) is charged to the player who moved.
6. **No draw offers, takebacks or chat** yet. A game ends by mate, stalemate or the other draw rules, resignation, time, or someone leaving.
7. **A pulled cable is not noticed** until someone leaves or makes a move (no keep-alive). A game where nobody moves stays open until someone leaves.
8. The opening explorer is only *hidden* during LAN games; engine analysis and teacher notes are blocked in the core.
9. Each computer saves the finished game in its own database. The opponent appears as "Ana (LAN)" in your stats; LAN games are not Elo-rated. The live test added a few of these games to this PC's database.

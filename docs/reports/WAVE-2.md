# Roadmap part 2 — report (one section per feature)

Each section below was built, tested and exercised live (CDP-driven app windows) before the next one started.

---

## A — Player chat (hotseat + LAN)

**Files:** `src-tauri/src/chat.rs` (new), `app.rs` (`chat_list`, `chat_send`, chat in `Session`, PGN on record, setting `chatSave`), `lan.rs` (`Chat` message), `ui/chat.tsx` (new), `App.tsx`, `api.ts`, `styles.css`, locales.

**What it does**
- A "Chat" card appears in games between people:
  - in hotseat (two human seats on one PC) you pick who is writing;
  - over LAN you always write as yourself.
- Free text up to 280 characters, plus 6 quick phrases ("Good game!", "Good luck!", "Thanks!", "Wow, nice move!", "Takeback?", "Draw?").
- Quick phrases travel as keys, so each side sees them in its own language.
- Each message shows a colour avatar with the initial, the name and the time.
- Optional switch "Save the chat into the game record": the chat goes into the PGN as one `{Chat: …}` comment before the first move (time in UTC). The PGN still imports.
- The core checks who may speak:
  - games against engines are refused;
  - a LAN message is always labelled with the peer's name, whatever it claims.
- The core also cleans text and keeps at most 500 messages.

**Verified**
- Rust:
  - `chat::messages_are_cleaned_and_capped`;
  - `chat::chat_goes_into_the_pgn_and_still_parses`;
  - the LAN game test now also chats both ways and checks that the sender name comes from the connection.
- Live:
  - hotseat: "Hola, ¿empezamos?" as White, the quick phrase "¡Suerte!", then "Gracias, igualmente" as Black;
  - an empty message and chat in an engine game are refused, and the card is hidden there;
  - LAN: "Hola Ana, suerte" from Luis reached Ana, and Ana's quick phrase showed as "¡Buena partida!" for Luis;
  - with saving on, the stored PGN contains `{Chat: [16:21 UTC] Luis: Hola Ana, suerte | [16:21 UTC] Ana: ¡Buena partida!}`;
  - no console errors.
- Screenshots: `docs/screenshots/s2a-chat-hotseat.png`, `s2a-chat-lan-host.png`, `s2a-chat-lan-guest.png`.

**Honest notes:** "Takeback?" and "Draw?" are only chat phrases here; real draw offers and takebacks come in "Finish LAN". Times in the PGN are UTC.

---

## B — Engine roundtable (council + live banter)

**Files:**
- New: `src-tauri/src/roundtable.rs`, `llm.rs`.
- Changed: `mods.rs` (mods can add `personalities`), `engines/mod.rs` (`think_in_style`), `tournament.rs` (live hook gets the decision), `app.rs` (`roundtable_council`, `roundtable_stop`, banter in `engine_move` and tournaments, settings `banter`, `llmEndpoint`, `llmModel`).
- UI: `ui/roundtable.tsx` (new), `App.tsx`, `api.ts`, `compete.tsx`, styles, locales.
- New mod: `mods/roundtable/` with 5 original voices (Blaze/Brasa, Sage/Sabia, Bastion/Bastión, Troubadour/Trovador, Professor/Profesora). Each has an SVG avatar and a phrase bank in English and Spanish.

**How the lines are made (no AI)**
- Each line is a phrase from the personality's bank, filled with concrete engine data:
  - `{san}`: its best move;
  - `{eval}`: its evaluation;
  - `{reply}`: the reply it expects;
  - `{other}` / `{otherSan}` / `{otherEval}`: another voice and how *this* voice rates that voice's move.
- Choices are deterministic per position. The card says so in a tooltip ("con datos del motor").
- Each voice analyses with its **own style's** evaluation weights (new `think_in_style`), so they really can disagree. Before this fix, analysis mode used one neutral engine for everybody, and the test caught it.

**Modes**
1. **Council:** pick 2–6 voices and press "Convocar al consejo".
   - Lines arrive one by one.
   - Each voice gives its move and either agrees or disagrees with the previous speaker.
   - Then the majority's voice answers up to two dissenters, quoting its own eval of their move.
   - A "mood" line appears when someone sees ±3.
   - Hovering a line draws its move on the board.
2. **Banter** (switch, off by default), during engine-vs-engine games and while watching a tournament:
   - at most one line per move;
   - spaced several plies apart, except captures and checks;
   - either the mover comments or the opponent reacts to whether it predicted the move;
   - winning/losing is announced once.

**Mod-extensible:** a mod lists `"personalities": [...]` with `id`, a name per language, `style`, `elo`, `avatar` (SVG, sanitized) and `phrases` per language and kind. Validation checks:
- an English name and the open/agree/disagree phrases are present;
- only known kinds and placeholders are used;
- each phrase is at most 240 characters, and a voice has at most 600 phrases.

**Optional LLM hook** (off by default):
- Set a model address under "Modelo de lenguaje local". Only `http://127.0.0.1`, `localhost` or `[::1]` is accepted, with no DNS.
- It uses the Ollama `/api/generate` format and can also read OpenAI-style `choices` replies.
- The model only rephrases a finished line. If its text drops the move or the eval, or the model is down or slow, the template line is kept.
- Rephrased lines are marked "modelo local".

**Verified**
- Rust (all pass):
  - `bundled_personalities_load_and_validate`: 5 voices, every kind in en and es.
  - `validation_rejects_bad_phrase_banks`.
  - `council_lines_cite_real_moves_and_react_correctly`: each line names a legal move, agree/disagree matches the moves actually chosen, and no placeholder is left unfilled.
  - `voices_keep_their_style_when_analysing`.
  - `banter_is_readable_during_an_engine_game`: two real engines, 40 plies; at most one line per move and fewer than one line per two plies.
  - `banter_reacts_to_predictions_and_says_moods_once`.
  - `llm::only_local_endpoints_are_accepted`: public hosts, LAN IPs, https and DNS names are refused.
  - `llm::a_rephrase_must_keep_the_move_and_eval`: tested against a fake local model, one that "lies" about the move, and a dead port.
- Live:
  - **Council** on an open Sicilian after 5…a6:
    - Brasa "¡Bg5! … +0.22";
    - Sabia agrees;
    - Bastión "Bg5 deja agujeros… Bc4 es más seguro (+0.26)";
    - Trovador "¿Bc4? ¡Prosa, Bastión! Be3 es poesía (+0.28)";
    - Profesora prefers Bg5 (+0.16);
    - then Brasa answers: "Para mí Bc4 vale solo +0.18, Bastión. Bg5 da +0.22", and the same for Be3.
  - Hovering a line drew its arrow.
  - **Banter:** 4 lines in a 23-ply engine game, and 16 lines in a long fast tournament game being watched. Every line named the real move.
  - No console errors. Banter was switched back off.
- Screenshots: `s2b-council.png`, `s2b-banter.png`.

**Honest notes:**
- The roundtable uses the internal engine (UCI engines are not voices).
- Evaluations come from short searches (0.6 s per voice), so they are rough.
- The phrases are templates, so they repeat over long sessions.
- The LLM hook was tested against a fake local server. A real Ollama was not installed here.

---

## 1 — Your rating + weakness map

**Files:**
- New: `src-tauri/src/profile.rs`.
- `data.rs`: `clocks` column (migration), `HumanGame`, `human_games()`.
- `app.rs`: `profile_rating`, `profile_weakness`, `profile_analyze`; every timed game now records the mover's remaining time after each ply (`Session.move_clocks`, saved with the game).
- UI: `ui/profile.tsx` (new), `learn.tsx`, `App.tsx`, `api.ts`, styles, locales.

**How it works (said in the UI tooltip):**
- **Rating:**
  - It counts only your standard games against an engine **with an ELO setting**, and that setting is taken as the opponent's rating. The engine's ELO limiter is itself an approximation.
  - The first 5 games give a performance rating (average opponent + 400·(W−L)/N); after that, normal Elo updates (K 40 for the first 20 games, then 20).
  - Provisional under 10 games. It also shows the last-20 performance and your W/D/L.
  - Games against engines without an ELO setting are counted separately, not rated.
- **Weakness map:**
  - Reuses the post-game review cache, with the same key as "Revisar partida". "Revisar N partidas más" reviews the pending ones in the background, with a progress counter.
  - It groups your moves by phase:
    - **opening:** first 12 moves;
    - **endgame:** each side has at most a rook and a minor piece, or less;
    - **middlegame:** the rest.
  - For each phase it gives errors per 10 moves and the average winning chance lost.
  - **Missed tactics:** the best move was a capture or a check.
  - **Pieces left hanging:** after your mistake, the engine's best reply captures.
  - **Time trouble:** only for games with clocks. It compares your errors when your clock was under max(10 %, 15 s) with your normal rate.
  - Your 8 costliest moves are listed; clicking one opens that game at that move.

**Verified**
- Rust:
  - `profile::rating_follows_results`: 50 % against 1500 stays around 1500, all wins give ≥ 1800, all losses give ≤ 1200, plus the provisional flag and result parsing.
  - `profile::weakness_groups_errors_by_phase_tactics_and_time`: a scripted review checks the phase counts, one missed tactic, one hung piece, the example order, and low-time vs normal error rates.
- Live:
  - A timed game against a 900-ELO engine was recorded with clock times, and the rating went from 2 to 3 rated games (900, provisional).
  - "Revisar 17 partidas más" reviewed all 17 of your stored games.
  - The map showed "Más errores por jugada: Apertura" with bars, 2 hung pieces, and examples like "Jugada 5: Nc3 en vez de Ne5 · dejó una pieza colgada".
  - Clicking that example opened game 36 at ply 9 (Nc3) and closed the drawer.
  - Hovering the chart showed the tooltip "900 · vs ChessForge Internal 900: derrota".
  - No console errors.
- Screenshots: `s2c-profile.png`, `s2c-profile-examples.png`.

**Honest notes:**
- Your test database has few, short games, so the current numbers mean little; they become useful after real games.
- Time-trouble data exists only for timed games played from now on.
- Phases are rules of thumb.

---

## 2 — Eval graph + explanations in the review

**Files:**
- `src-tauri/src/review.rs`: `Explanation`, `explain`, `walk`. The cache key is now `v2`, so reviews without explanations are recomputed.
- `profile.rs` (test fixture), `ui/review.tsx` (`whyText`, hover, key moments), `App.tsx`, `api.ts`, styles, locales.

**What it does**
- The advantage curve (already clickable) now has a hover crosshair and a caption line, for example "3… Nc6 · +8.84 · Buena".
- Every inaccuracy, mistake, blunder or missed win carries an **explanation built from the engine's real lines**:
  - **allowsMate:** the engine's reply line after your move mates.
  - **dropsPiece:** within 4 plies of the reply line you are ≥ 2.5 pawns worse; it names the most valuable piece you lose.
  - **missedMate / missedWin:** the best line mated, or won material, naming the piece.
  - **better:** otherwise; it cites both the best move and the engine's continuation.
- The current move shows its sentence. A "Momentos clave" list (mistakes, blunders, misses) jumps to each one.

**Verified**
- Rust:
  - `reviews_a_short_game_with_a_blunder`: …Nf6?? is "allowsMate" and its line starts with the real "Qxf7#".
  - `explanations_name_the_lost_piece_and_the_real_line`: 2…Qh4?? is "dropsPiece: queen" with the line "Nxh4…"; a missed free queen is "missedWin: queen".
- Live:
  - The game 1.e4 e5 2.Nf3 Qh4?? … was reviewed.
  - Key moment: "2… Qh4 — Qh4 pierde material (dama) ante Nxh4: Nxh4 Nf6 Nc3 Nc6".
  - The hover caption showed "3. Nxh4 · +9.04 · Buena", and clicking the curve moved the board.
  - No console errors.
- Screenshot: `s2d-review.png`.

**Honest note:** the lines come from the same short review search (250 ms per position by default), so in sharp positions the "why" is only as deep as that search.

---

## 3 — Finish LAN: draws, takebacks, chat, spectators

**Files:**
- `src-tauri/src/lan.rs`: new messages `Offer`, `Answer`, `Spectate`, `Undo` and `Agreed`, plus `Hello.watch`; pending offers; the host's spectator list; `snapshot`, `watch_start`, `apply_watch`, `settle_offer`, `offer`, `answer`.
- `core/game.rs` (`undo_last`), `clock.rs` (`restart`).
- `app.rs`: `lan_offer`, `lan_answer`, `lan_join(watch)`; spectators can't move, resign or chat.
- UI: `ui/lan.tsx` (`LanBar`, the "join as spectator" switch, spectator count), `App.tsx`, `api.ts`, styles, locales. Chat (section A) also runs over LAN.

**Rules (enforced in Rust):**
- One offer at a time. You can only ask to take back **your own** last move.
- A move cancels any pending offer.
- Accepting applies the result on both computers:
  - **draw:** recorded as "de mutuo acuerdo";
  - **takeback:** the move is removed and its player is on move again; the host re-syncs both clocks.
- Spectators:
  - The host keeps listening after the opponent joins and accepts up to 8 spectators.
  - Each gets a snapshot (board, every move replayed and checked, names, clocks) and then every event live.
  - Spectators can't move, resign, offer, chat or see engine help, and don't save the game.
  - A third *player* is refused with "Esta partida ya tiene dos jugadores (entra como espectador para mirar)".
- Everything stays local-network only.

**Verified**
- Rust:
  - `lan::draws_and_takebacks_need_consent`: a takeback of the opponent's move is refused, and only one offer at a time is allowed; a declined offer changes nothing; an accepted takeback brings both boards back with White on move; a move cancels an offer; an agreed draw ends both games the same way.
  - `lan::spectators_see_the_game_but_cannot_touch_it`: snapshot after 2 moves; live moves from both sides; the spectator can't move (even with God mode) or offer, and doesn't record; a third player is refused; the result and the host leaving reach the spectator.
  - All 6 LAN tests pass, 3 runs in a row.
- Live, three windows (A host, B opponent, C spectator):
  - A played e4 and pressed "Pedir deshacer". B's bar showed "Ana pide deshacer su última jugada. Aceptar / Rechazar". B accepted, and both boards went back to the start.
  - C turned on "Entrar como espectador" in the LAN drawer and joined. C saw "Mirando Ana – Luis" with the moves d4 d5, and then c4 live.
  - A's bar showed "Espectadores: 1". C's attempts to move or chat were refused.
  - B offered a draw and A declined (the game went on). A offered and B accepted, and all three windows showed "Tablas — de mutuo acuerdo".
  - No console errors in any window.
- Screenshots: `s2e-lan-offer.png`, `s2e-lan-spectator.png`.

**Honest notes:**
- Spectators don't receive the players' chat.
- A spectator who joins after the game ended sees the final position but not how it ended (resignation, time).
- Tested on one PC with three windows, not on separate machines.

---

## Training — spaced repetition, guess the move, visualization, daily plan, repertoire

**Files:**
- New: `src-tauri/src/training.rs` (cards, daily plan, streaks, scoring, veil).
- `data.rs`: tables `srs`, `daily`, `repertoire`, and `random_game`.
- `app.rs`:
  - commands `daily_status`, `srs_due_list`, `srs_opening_load/attempt`, `guess_start/move`, `calc_start/answer`, `set_veil`, `rep_add/here/delete`;
  - `trainer_start(source)`, per-game `Training` state, and hooks in puzzles, the trainer, endgames and resign;
  - setting `tzOffset`, so "today" is your local day.
- `core`: none.
- UI: `ui/training.tsx` (new), `learn.tsx`, `App.tsx`, `Board.tsx` (ghost discs), `api.ts`, `i18n.ts` ("illegal move X" is now translated), styles, locales.

**What it does (all scoring, scheduling and visibility in Rust):**
- **Spaced repetition:** a small SM-2 variant.
  - A missed puzzle, or a wrong turn in your opening book, becomes a card.
  - A miss brings it back in 10 min; right answers push it to 1 day, then 3, then × ease.
  - Opening cards are drilled on the position; any move from your book counts.
- **Daily plan and streak:** 2 puzzles + 1 opening (5 in-book trainer moves, or a correct card) + 1 endgame (one that ends).
  - It uses your local calendar day.
  - The streak counts complete days and survives until today ends. The best streak is kept.
  - Each row has a "Go" button.
- **Guess the move:** replays a random stored game.
  - You guess each move of one side: 2 points for the real move, 1 for the engine's choice (0.3 s search).
  - Then the real move is played.
- **Calculate 3 moves:** a frozen position from a stored game plus the next 3 moves as text.
  - You type the best move of the final position (SAN or UCI).
  - It is graded against a 0.6 s engine ranking: best = 2, within 60 cp = 1. Then the line is played out on the board.
- **Visualization:**
  - **Ghost pieces** keep only the team colour; **blindfold** hides every piece and the FEN. The core sends the hidden view.
  - Engine arrows are hidden while veiled.
  - A 30-second **coordinates game** (click the named square, either orientation, best score kept).
- **Your repertoire:**
  - Add the move on the board to your White or Black repertoire, with a note; list or remove the moves at the current position.
  - **Practise:** your moves must match, and replies come from your repertoire (falling back to your book).

**Verified**
- Rust:
  - `training::cards_grow_on_success_and_come_back_after_a_miss`;
  - `local_days_and_streaks` (UTC−3 at 02:00 UTC is still yesterday; broken and alive streaks; best streak);
  - `guess_and_calc_scoring`;
  - `data::training_tables_round_trip` (due cards, the daily plan completing a day, rejecting a bad task name, repertoire add/note/delete per side).
  - All 86 Rust tests pass.
- Live (window A):
  - The plan started at 0/2, 0/1, 0/1.
  - Puzzle solved: 2/2.
  - Trainer: playing h4 against a book of "e4 Nc3 c4 d4 d3 Na3 f3" created a card. Drilling it: a3 ✗ (the book was shown), e4 ✓, opening 1/1.
  - An endgame from the plan, resigned: 1/1. The day was complete, with a streak of 1.
  - Guess (UI): "Nc3: en la partida fue c4; el motor prefería c4", 0/6 after three guesses.
  - Calculate (UI): the line "Qb5 Na7 Qa6", then "¡Nc6 es la mejor jugada!".
  - Ghost: 32 discs. Blindfold: 0 pieces drawn and the FEN hidden.
  - Coordinates: 3✓ 1✗.
  - Repertoire: 1.e4 e5 stored. Practising as White, e4 was "En tu libro" and the reply e5 came from the repertoire; d4 was reported as outside it.
  - No console errors.
- Screenshots: `s2f-daily.png`, `s2f-guess.png`, `s2f-calc.png`, `s2f-ghost.png`, `s2f-repertoire.png`.

**Honest notes:**
- Guess and Calculate need stored games of 20+ plies; your imported or played games are used.
- Engine judgements come from short searches.
- In the live test the "wrong" puzzle answer was as good as the solution, so it counted as solved. The card path for a real miss is covered by the Rust tests, not live.
- The practice card still says "libro" when practising the repertoire.

---

## Rivals & story — personality bots, campaign, human-like mistakes

**Files:**
- New: `src-tauri/src/campaign.rs`.
- `engines/styles/mod.rs` (`natural_mistake`, `Candidate.greedy`), `engines/mod.rs` (`EngineSpec.persona`, the material gain per move, test).
- `roundtable.rs` (`banter_as`: a rival speaks as its own personality), `mods.rs` (`ThemeDesc.reward`).
- `app.rs`: `campaign_list`, `campaign_start`, the game-end hook, reward themes hidden until earned, and anti-cheat (changing seats abandons a level; God mode is off in a level).
- New mod `mods/campaign/` (3 original reward themes: Bronze, Silver, Gold).
- UI: `ui/rivals.tsx` (new), `App.tsx` (rival name, avatar and speech bubble on the player strip), `api.ts`, styles, locales.

**What it does**
- **Rivals:**
  - The 5 roundtable characters are playable bots: Professor 2000, Blaze 1900, Troubadour 1800, Sage 1850 and Bastion 1750.
  - Each plays at its ELO with its style, and you pick your colour.
  - The bot talks during the game. Its lines are built from its real moves, as in the roundtable, and it speaks even with banter off.
  - Its latest line shows as a bubble next to its name.
- **Campaign:** 6 levels of rising strength.
  - Professor 700; Bastion 900 (you play Black); Sage 1100 in a K+R vs K ending; Troubadour 1300 in a King's Gambit (Black); Blaze 1600; Professor 1900 (Black, a draw is enough).
  - Winning a level opens the next one.
  - Levels 2, 4 and 6 unlock the Bronze, Silver and Gold themes; they stay hidden until then and then appear in Themes, with a toast.
  - Progress is stored in the database.
- **Human-like mistakes** (an approximation, said in the UI): when an ELO-limited engine errs, it now judges the moves the way a weaker player does.
  - Captures and checks are seen first, and the material won right away counts fully.
  - How bad the move really is counts only a tenth.
  - So its errors look like grabbing a defended pawn and missing the reply, not random moves.
  - This applies to the "Human-like" style and to every ELO-limited engine.

**Verified**
- Rust:
  - `campaign::levels_unlock_in_order_and_goals_are_checked`: levels open in order, win and draw goals, legal FENs, the rivals exist, 3 reward themes.
  - `app::campaign_tests::winning_a_level_unlocks_the_next_and_its_reward`:
    - a mate as White wins level 1;
    - being mated while playing Black does not win level 2, and a Fool's mate by Black does;
    - after that, "bronze" appears in the catalog and "gold" does not.
  - `engines::weak_engines_make_natural_mistakes`:
    - In "4k3/8/5n2/3p4/8/8/8/3QK3", only Qxd5?? loses (Nxd5).
    - An 800 "human" grabs it at least 6 times in 200 (about 16 in practice). A 2400 never does, and an 800 default engine also falls for it.
    - 8/8 stable runs.
  - All 89 Rust tests pass.
- Live:
  - Play drawer: the rivals list and the campaign (level 1 open; levels 2–6 locked, with rewards "Premio: Bronze / Silver / Gold").
  - Brasa as White: after "…dxc4" her bubble said "¡dxc4! Mantengo la presión.".
  - Level 1 started against "Profesora · Normal · 700" with her avatar.
  - God mode on her turn was refused ("God mode is off during a campaign level"), and starting level 3 was refused ("win the previous level first").
  - No console errors.
- Screenshots: `s2g-rivals-campaign.png`, `s2g-rival-game.png`.

**Honest notes:**
- I did not win a level by playing it in the UI. The full unlock path (win → next level → theme appears) is proven in the Rust test with real mates in the session.
- Rivals comment on their own moves only, not on yours.
- The human-like model is a heuristic; for real human imitation a Maia network can still be added as a UCI engine.

---

## Variants — Antichess, Racing Kings, Horde, Fog of war

(Duck Chess, Bughouse and the visual rule editor are **not built**: see "Open decisions" at the end.)

**Files:**
- `core/descriptor.rs`: new board rules `antichess`, `noChecks`, `goalRace`, `fog`; `PieceDesc.looksLike`.
- `core/rules.rs`:
  - forced captures in `pseudo_moves`;
  - no-check legality in `illegal_after`;
  - winners for "lost all pieces" and the Racing Kings race;
  - `royal_team`: a side without a king is eliminated when it has no pieces left;
  - `visible()` for fog;
  - relaxed board validation.
- `core/game.rs` (antichess "no moves left" wins; Racing Kings draw).
- `engines/internal` (Antichess material counts against you; terminal scores).
- `app.rs`: fog view (`fog_viewer`, `apply_fog`), and engine help off in fog.
- New mod pieces (`commoner`, `racing-king`, `horde-pawn`) and 4 boards in `mods/variants/`.
- UI: fog shading, borrowed art (`looksLike`), hidden-move handling, strings.

**Rules (all in Rust, shared by the game and the engine):**
- **Antichess:** if a capture exists you must capture. The king is an ordinary piece. Losing all your pieces, or having no move, **wins**. The engine plays it (it offers material).
- **Racing Kings:** no pawns. No move may give check or leave your king in check. The first king on the 8th rank wins; if White arrives first and Black can arrive on its very next move, it is a draw.
- **Horde:** White has 36 pawns and no king, and its first-rank pawns may double-step. Black wins by capturing every white piece, White by checkmate. Stalemate is a draw.
- **Fog of war:** kings are captured, not mated.
  - You see only your pieces and the squares they can move to; the rest is shaded.
  - The opponent's moves show as "?" and its last-move highlight is hidden when you can't see it.
  - No FEN or check marks. Engine analysis, hints and the teacher are refused by the core, and the engine's move line is hidden.
  - The viewer is: your side against an engine or over LAN; the side to move when two people share a computer; nobody (the whole board) when engines play each other.

**Verified**
- Rust:
  - `antichess_forces_captures_and_losing_everything_wins`;
  - `racing_kings_forbid_checks_and_race_to_the_eighth_rank` (no legal move gives check; the draw when Black catches up; the win when Black is too far);
  - `horde_pawns_double_step_from_the_first_rank_and_die_out`;
  - `fog_shows_only_your_pieces_and_their_moves`;
  - the existing `the_internal_engine_plays_every_variant` now also plays the 4 new boards.
  - 93 Rust tests pass.
- Live:
  - Antichess: after 1.e3 the engine answered …b5, and your only legal move was the forced Bxb5.
  - Racing Kings: 21 legal moves at the start.
  - Horde: 52 pieces, only the 8 front pawns can move, and the engine answered d5 with …e6.
  - Fog: 32 squares hidden at the start. After e4, the engine's move shows as "?" and only the enemy piece you can see appears; analysis was refused with "analysis is off in fog of war".
  - A leak was found and fixed during the test: the engine's last move was shown in the analysis card.
  - No console errors.
- Screenshots: `s2h-antichess.png`, `s2h-racing.png`, `s2h-horde.png`, `s2h-fog.png`.

**Honest notes:**
- In fog the internal engine sees the whole board (it is not playing with hidden information).
- Variants use the internal engine only.

---

## Games & data — annotations, visual stats, correspondence

**Files:**
- New: `core/annot.rs` (`Annotation`, NAGs, `[%cal]` / `[%csl]` read and write).
- `core/game.rs` (`pgn_with`), `core/pgn.rs` (keeps comments, `$n` NAGs and suffix symbols like `e4!?`), `profile.rs` (`visual`, `month_of`).
- `app.rs`: `annotate`, `stats_visual`, `corr_export` / `corr_import`; notes in the session and the view; annotated PGN on export and when a game is recorded; notes reloaded with stored or PGN games.
- UI: `ui/annot.tsx` (new), `Board.tsx` (right-click drawing, rings), `panels.tsx` (symbols and a comment dot in the move list), `App.tsx`, `api.ts`, styles, locales.

**What it does**
- **Annotations:**
  - **Drawing:** right-click the board: drag for an arrow, click for a circle. Colour by key: none = green, Shift red, Ctrl blue, Alt yellow. Doing the same again removes it.
  - **"Tus notas" card:** a symbol (! ? !! ?? !? ?!) and a comment for the current move (or before the first move).
  - Everything is saved per move and written into the PGN the standard way, `2. Nf3 $5 {[%cal Gf1b5] [%csl Re5] Jugada natural}`, so other chess programs read it.
  - Our parser reads it back, and also reads other programs' `e4!?` style.
  - Annotations are off in fog of war.
- **Visual stats** (Database drawer):
  - a heat map of the squares you move to (single-hue scale with a legend and per-square tooltip);
  - your results by opening (ECO name, W/D/L bar plus numbers);
  - score by month.
  - Results come from the stored result, so resignations and timeouts count. A bug found live here was fixed: all games showed as draws.
- **Correspondence without a network:**
  - "Guardar mi jugada como archivo…" writes a small `.cfcorr` (board, start, moves, names, notes).
  - The other person opens it with "Abrir un archivo recibido…", plays, and sends it back.
  - Every move is replayed and checked on opening: an illegal move is reported by its number, and a foreign or oversized file is refused.

**Verified**
- Rust:
  - `annotations_clean_and_round_trip_through_comments`;
  - `annotated_pgn_round_trips` (out to PGN and back, identical; suffix symbols from other programs);
  - `visual_stats_count_squares_openings_and_months` (local months across a timezone, W/D/L from scores);
  - `correspondence_files_round_trip_and_are_checked` (moves and notes survive; "move 3 in the file is illegal (g1g3)"; foreign file refused; wrong extension refused).
- Live:
  - After 1.e4 e5 2.Nf3: right-drag f1→b5 drew a green arrow, Shift-click on e5 a red circle, and Ctrl-drag b1→c3 a blue arrow; repeating it removed it.
  - The "!?" chip and the comment "Jugada natural" gave "Nf3!?" in the move list.
  - `export_pgn` gave `1. e4 e5 2. Nf3 $5 {[%cal Gf1b5] [%csl Re5] Jugada natural} *`.
  - Correspondence round trip: "Ana – Luis, 3 plies, e4 e5 Nf3", note kept.
  - Visual stats over your 19 games: C44 4/0/4, C20 3/0/3…; November 42 %.
  - No console errors.
- Screenshots: `s2i-annotations.png`, `s2i-visual-stats.png`.

**Honest notes:**
- The save/open dialogs were not clicked through; the same commands were called with a path.
- Variations (side lines) in imported PGNs are still skipped.

---

## Platform — profiles, portable, view modes, fullscreen, touch, 3D (partly verified)

**Files:**
- New: `src-tauri/src/profiles.rs`, `ui/platform.tsx`, `ui/Board3D.tsx`.
- Changed: `lib.rs` (portable data folder), `app.rs` (`profiles_*` commands; opens the active profile's database), the capabilities (fullscreen), `settings.tsx` (Vista and Perfiles sections, 3D toggle), `App.tsx`, styles, locales, `CREDITS.md` (three.js, MIT).

**What it does**
- **Local profiles:** one database per person. A new profile inherits the admin key (no new notice), preferences and engines. Switching profiles reloads the app. The main and active profiles cannot be deleted, and deleting asks for confirmation.
- **Portable mode:** with `portable.txt` next to the program, data lives in `ChessForgeData` beside it.
- **View modes:**
  - **Presentation:** no rail and no side panel; for teaching.
  - **Streamer:** board and clocks only, optionally on a chroma-green background for OBS.
  - Esc leaves either mode; F11 toggles fullscreen.
- **Touch:** larger tap targets on touch screens.
- **3D board** (experimental, off by default): three.js, loaded on demand. Drag to orbit; click a piece, then a square. Promotions choose the queen.

**Verified**
- Rust:
  - `profiles::registry_adds_names_saves_and_protects_main` (includes portable detection);
  - `profiles_keep_data_apart_and_share_the_key`.
- UI tests pass and the build is clean.
- Live:
  - Presentation hid the rail and side panel; Esc returned to normal.
  - Streamer + chroma: no top bar, background rgb(0,177,64).
  - Fullscreen on → true, off → false.
  - Profile "Luis" was created and switched to, with its own empty daily plan and no key notice, then switched back to main.
  - The 3D board rendered (573×573 canvas).

**Not verified (usage limit reached):**
- Making a move by clicking in the 3D board.
- Presentation / streamer screenshots were not reviewed.
- The profiles part of the live test only ran once; one assertion of the script crashed after reloading.

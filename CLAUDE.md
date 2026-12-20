# Working on Bank Bobbery (Rust)

A single-crate Bevy 0.19 game (same Bevy as `../bims2_bevy`, so builds can
run `--offline` from the shared cargo cache). `README.md` covers what the
game is. This file covers how to work on it.

## Code style

- Keep the code clean and short: the fewest lines that do the job clearly.
  No speculative helpers, layers or options.
- Minimal comments: only what a future reader (you) could not get from the
  code itself, such as a non-obvious reason or a trap. No narration, no
  restating the code, no long doc headers.
- Lightweight tests: a few fast ones that pin what matters (the movement's
  numbers, the map's reachability). No broad or slow test suites.

## Build, test, look

- Work inside `nix-shell shell.nix`, which provides cargo, the runtime libs,
  ALSA (linked by Bevy's audio) and weston. Smoke runs are silent; a sound
  is only heard in a normal run. `cargo build --offline`, `cargo test --offline`,
  `cargo clippy --offline --all-targets` (keep it warning-free), and
  `rustfmt --edition 2024 src/*.rs src/*/*.rs`.
- The headless server is the same crate without the default `client`
  feature: `cargo clippy --offline --all-targets --no-default-features --target-dir
  target/server` (warning-free too) and `cargo build` likewise give
  `target/server/debug/bankbobbery`, which always serves. Its own target
  directory keeps the two builds from overwriting each other.
  `nix build .#bankbobbery-server` is what bank.buggly.de runs
  (`~/nixcfg/nixos/server/games/bank-bobbery.nix`); `.#bankbobbery` is the game.
- `cargo build` proves nothing about the picture, so look at a screenshot:
  `BB_SEED=6 BB_SMOKE_FRAMES=150 BB_SCREENSHOT=shot.png ./hidden target/debug/bankbobbery`.
  Smoke frames are paced at 60 fps. The shader compiles during the first
  second or so, so a screenshot taken before about frame 90 may be missing
  layers.
- To check the frame rate, add `BB_UNPACED=1` and read the "smoke run: …
  fps" line. On the RX 7800 XT, in a dev build, it is about 800 fps at
  1400×900 (720 with the flashlight off, 760 with it on in a dark room).
- `BB_SEED=6 target/server/debug/bankbobbery` (or `target/debug/bankbobbery
  --server`) runs the bank headless, logging the guard every 5 s, and
  listens on `ws://127.0.0.1:8791` (`HOST`, `PORT`); once everybody has
  left, it opens a new bank. `./hidden target/debug/bankbobbery --connect
  ws://127.0.0.1:8791` joins it (`BB_KEYS` and `BB_AIM` work, `BB_SPAWN`
  does not: the server places him); two at once see each other.
  `BB_LAG=40` on both delays what each receives by 40 ms (±10, 1 % lost).
  Start the server with `setsid … < /dev/null &`, and kill it by name
  (`kill $(pgrep -x bankbobbery)`): `pkill -f` and `pgrep -f` match their
  own shell.
- `SEED=n cargo test print_map -- --ignored --nocapture` prints a map as
  ASCII (`#` brick, `=` drywall, `V` vault, `:` glass, `D` door, `o`
  furniture, letters for rooms).

## Where things are

| file | what it does |
| --- | --- |
| `src/main.rs` | `game()`, the plugins that run the game whether drawn or not; `--server` (`serve`: `MinimalPlugins` and `game()`); `open_bank`, what both need of a new bank; `WorldPart`, `drawn` |
| `src/client.rs` | the game as a player sees it: the window, camera, HUD, `build_map` (offline, or the server's bank) |
| `src/X/client.rs` | the drawn, heard and keyed part of module `X` (player, guard, doors, guns, throw, smash, sound, hearing, dev, net), only in the `client` build; a child module, so it reads `X`'s private fields |
| `src/movement.rs` | bims' steered walk: `Body`, `Steer`, `Solids`, `Aabb::push_out_round`. Pure arithmetic, stepped at 60 Hz. `Body::strays`: how far apart two steps of one body may land before a client is rolled back |
| `src/map.rs` | the generator: tiles, rooms, props, lamps; `solids()` for movement, `occluders()` for the ray tracer; `Zone` per room kind and `Map::zone(x, y)` (outside public, a doorway the stricter side) |
| `src/paint.rs` | `Painter` (vertex-coloured triangles) and every prop's, the robber's and the guard's picture |
| `src/render.rs` | `WorldMaterial`, the grid textures, spawning a map, writing the robber, the flashlight and the lamps each frame; `ShowZones` for the shader |
| `src/shaders/world.wgsl` | the per-pixel ray tracing (lamp and flashlight shadows), the procedural floors and walls, the zones' hazard tape (`zone_tape`) and the Z tint |
| `src/player.rs` | a robber is an entity (`spawn_robber`: `Player`, `Controls`, `Inventory`, `Gunplay`, `Spotted`, `Gestures`, `Ops`; the client adds `Shown`, `Reach`, `Swing` and his picture's parts as descendants), `Me` the one this machine plays; `Terrain` (solids, cover, thickets) is shared; input → `Me`'s `Controls` (PreUpdate), every robber's fixed step (FixedUpdate), quick slots and `Ops` made, the pictures blended between steps, camera, zoom |
| `src/doors.rs` | door leaves (`Map::doors`): pushed open within reach (and `Gestures::reach` for his arm), the glass entrance by sensor; how shut each is goes into `DoorGrid` (bytes per tile, read by sight, hearing and shots, copied to the doors texture), the leaves drawn as `Me` last saw them |
| `src/guard.rs` | the guard: T then a click gives him a path over `Map::free` tiles, his fixed step along it, his picture; seeing a robber (`detect`, every robber; he keeps to his `target`, else the nearest) he chases, losing him he runs to `last_seen`, marked by the robber's ghost; hearing a `Noise` or the robber's feet (`Sight::carry` reaching his tile) he goes to look, marked by a "?"; the "!"; E from behind knocks him out (`out`, `fall`: lying, blind and deaf, a "Zz"; `knocked_near` for his pockets); `Role::allowed(Zone)` (the robber is `ROBBER`, public): where he is allowed a guard ignores him unless he sees a `suspicious` act (a knockout, being armed), which makes him `wary`, after him anywhere until `last_seen` is gone |
| `src/hearing.rs` | how far the robber's feet carry (`feet`), and the ring showing how far a smash reaches: `Sight::carry` per tile into the `heard` texture (tiles of reach left), which the shader draws a faint ring from where it runs out |
| `src/sight.rs` | the shader's `seen` on the CPU over the same grids and `DoorGrid`'s bytes, for the guard |
| `src/inventory.rs` | the gear: items (a stack of coins is one, `count`) on cells of one grid (`GRID`) or in the hands, `fits`/`put`/`stow`/`add`/`remove`, quick slots; `Op`, a change asked for on the Tab screen, and `apply`, which does nothing if the kind named is no longer there |
| `src/inventory_ui.rs` | the Tab screen and the quick-slot bar (and the VICINITY panel of a knocked-out guard's pockets close by): one mesh rebuilt every frame (a child of the camera, scaled by its zoom, in logical pixels from the window's middle), UI text over it, drag and drop into `Me`'s `Ops` |
| `src/smash.rs` | the crowbar's left click: the window in front breaks (`Map::smash`), and everything built from the map is rebuilt; `Bank`, the map as it stands and its seed |
| `src/throw.rs` | coins (`Coin`, replicated): the range ring and landing marker in hand, thrown with a left click (`landing` short of solids), flying, plinging (a `Noise`), lying on the floor till a guard pockets them (`Guard::pockets`) or the robber picks one up (E) |
| `src/prompt.rs` | the "E ..." prompt: what E would do offers itself each frame (`Prompt`, cleared in `First`; the knockout first), shown where it says |
| `src/guns.rs` | pistols: the robber's aimed by `player::gun_line` (bims' carry onto the pointer), fired and reloaded, the guard's drawn when his target is `armed` and seen; hitscan `shoot` (`Sight::stops`), tracers, the reticle, health (`Gunplay`) |
| `src/sound.rs` | `Noise` messages; the client plays the old game's door and footstep samples (`sounds/*.ogg`, embedded) and walkers' loops, placed by distance and sight as `audio.js` did |
| `src/zones.rs` | Z toggles `ShowZones`; off limits (`ROBBER.allowed`), a frame round the screen and a banner flashing in as he steps in, in the zone's colour (as world.wgsl's `ZONE_*`) |
| `src/net.rs` | lightyear 0.30.1 over WebSockets, raw connection (no netcode keys): the protocol (`Hello`/`Welcome` first; `Player` predicted for its owner and interpolated for the rest, `Guard` interpolated, `Inventory`, `Gunplay`, `Spotted`, `Gestures`, `Leaf`, `Coin`, `BankState`; `Noise` and `Shot` to the clients, `Op` to the server), `Input` (a tick of `Controls`, presses counted), `ServerPlugin` (a robber per player of the same `PROTOCOL`, replication only after that, guards, leaves and coins shared, smashed windows in `BankState`, a new bank once all have left) |
| `src/net/client.rs` | `ClientPlugin`: `Online`, the handshake, `Me` on the robber it `Controlled`s, presses counted in `Pending`, `Ops` sent, the bank built from `BankState`, reconnecting (`redial`, all the server sent forgotten), the status line till a robber is ours |
| `src/dev.rs` | the `BB_*` switches for headless runs |

## Things easy to get wrong

- **Movement numbers are bims'.** `MARCH_SPEED` 216, `ACCEL` 330 × 4
  under the keys, instant stop, `SPRINT` 1.8, the roll 195 / 0.38 s / 1.1 s,
  `BODY_MARGIN` 23, `CORNER_ROUND` 1.5 × margin, `TILE` 52. The tests in
  `movement.rs` pin the feel. Change them only on purpose. `THICK` (half
  pace in a thicket) is ours, not bims'.
- **An opaque box must lie inside a solid one.** The flashlight's rays start
  at the robber's hand, so a body inside an opaque box would light nothing.
  Make every opaque prop solid; a test enforces this.
- **Sight** (`seen`): three rays from the eyes, blocked by walls and tall
  furniture, within 12 tiles in a lit room or outside and 5 in a dark one
  (`Map::lit`, in `extra.a`). Per room, not per pixel: by the light on each
  spot, far lamp pools showed as islands. Inside the flashlight's cone (`beam`) sight
  is the full 12 however dark it is. The flashlight's light (`torch_at`)
  casts its own shadows. Crouched (`misc.w`), the first half-height object
  a sight ray crosses hides what lies more than 2 tiles past it
  (`trace(.., low)`, the `low_boxes` texture, ids in `extra.b`). Which
  props are half height is `PropKind::is_low`.
- **What skips what in a trace.** A ray ignores the box of the object its
  target pixel is on (a cabinet's whole top is seen once its front is) and
  the box its source stands in (a lamp over furniture). For a pixel on a
  wall top, the trace is redone from the floor just past the wall's
  nearest open face or open diagonal (`wall_face`, chessboard distance, so
  each side's half-tile band meets the next square). Without that, rays
  graze along neighbouring wall tiles and draw saw-tooth shadows on the
  walls. Wall-top traces ignore furniture (`Spot.top`): it is lower than
  the wall, and that point often lies inside a shelf against it. Floor
  pixels under an object never skip it (`ground`), which is why a round
  pillar's square box darkens its plinth's corners.
- **Reserved WGSL words.** `from`, `target`, `filter`, `set`, `type` and
  `meta` are reserved, so naga refuses them as identifiers.
- **The tile textures are `Rgba8Unorm`, not sRGB.** They hold bytes (kinds,
  flags, box bounds) and are read with `textureLoad` × 255. Colours in the
  shader are written in sRGB and converted with `srgb()`. Vertex colours
  are linear (`paint::Hex::paint`).
- **Glowing vertices** (UV x = 1) ignore light altogether, so keep them for
  things that are lights: the street lamps' heads, the flashlight's lens,
  and the guard's "!", which must read in the dark.
  Screens, LEDs and the like are ordinary paint, or they shine in a dark
  room. Glow can go past white for the bloom.
- **The zone rides in `DoorGrid`'s fourth byte** (`Map::zone`, written
  once per map), so in the doors texture's alpha, for the tape and the Z
  tint (`P.map.w`). doors.rs only rewrites the first byte, and sight.rs
  ignores the fourth; keep it that way, or give zones their own texture.
- **Game or drawing.** Each plugin adds what the game does always, and
  `X::client::add` what is drawn, heard or read from the keys, which only
  the `client` build compiles and only `if crate::drawn(app)` adds: a
  `--server` has no window, no assets, no `Me`. So a game system never reads
  keys, the mouse, a texture or `Me`; a robber's E, left click and R reach it
  as `Controls::act`/`fire`/`reload`, and what it does is shown through
  messages (`Noise`, `guns::Shot`) and state (`Gestures` for a swing or a
  reach). Pictures are added by the client (`dress`, on `Added<Player>`,
  `Added<Guard>`, `Added<Leaf>`, `Added<Coin>`). Check the server build
  after moving anything: what it lacks fails there, not in the client.
- **`sees` means noticed, not merely in view.** In a zone the robber may be
  in, `detect` leaves `sees` false unless the guard is `wary`, so the "!",
  his gun (guns.rs) and the thicket rule follow it.
- **Several robbers, one `Me`.** Anything about a robber is a component on
  his entity, never a resource. What reads keys, the mouse, the camera, the
  HUD or the ear works on `Single<.., With<Me>>` (and so does nothing before
  the map is built); what the world does (the step, guards, doors, hearing)
  goes over every robber. Robbers are not hit by robbers' shots yet, and
  only `Me`'s flashlight lights the world (`write_params`); the others'
  show their lens (`Gestures::torch`).
- **Online, the game is the server's.** With `net::Online` every game
  system but `player::step` is off (`run_if(net::offline)`), and `step`
  skips `Interpolated` robbers: a client steps only its own, from
  `ActionState<Input>` (`take_input`), and lightyear replays those steps on
  a rollback, so `step` must stay a pure function of `Player`, `Controls`
  and `Terrain` (a roll starts when `Controls::roll`, a count, passes
  `Player::rolls`). Anything a client only draws (a leaf's `Drawn`, `Shown`)
  lives in its own component: a replicated one is overwritten by the
  server's. Changes to his things go as `Op`s, made on the server and shown
  at once here; the server's `Inventory` is the answer.
- **Presses are counts.** A tick the server did not get in time is filled
  with the last it did, so a flag would press twice or never: `Input`
  carries how many rolls, E's, clicks, R's and quick-slot keys so far, and
  `take_input` makes a press of each count gone up (`Taken`).
- **`PROTOCOL` (net.rs) goes up with any change to what crosses the line**
  (a replicated component, a message, `Input`, their order) **or to how a
  robber is stepped** (movement.rs, `player::step`, `Terrain`): the server
  sends nothing to a client of another, which tells its player to update.
  `Handshake`, `Hello` and `Welcome` are registered first and never change,
  so any two builds get that far.
- **Noises are messages** (`sound::Noise`): a sample to play, if there is
  one, and `loud`, how many tiles off a guard hears it. The sound plugin
  plays them, the guard listens to the same ones, and hearing.rs shows
  the glass's. How far one reaches is `Sight::carry`, a Dijkstra over tiles (a
  wall or shut door costs `THROUGH_WALL` more), the same for the guard and
  for the ring drawn, so what you see is what he hears.
- **A left click while T is armed is the guard's order**: `order` clears it
  so the crowbar does not swing (nor a coin fly) too. Otherwise a left click
  uses what is in hand: the crowbar smashes, a coin is thrown, the pistol
  fires. R reloads (only with the pistol in hand); a new bank is F5.
- **A pistol's `count` is the rounds in its magazine**, not a stack.
- **Items are indexed**: quick slots and drags hold indices into
  `Inventory::items`, so take items out only with `Inventory::remove`
  (or `use_one`), which keeps the quick slots right.
- **Sight is written twice**: `seen`/`trace` in world.wgsl and in
  `sight.rs`. Change one, change the other. The guard's check is traced
  from the robber to the guard (sight is mutual), so the crouched cover
  rule hides the robber from him exactly as it hides him from the robber.
  His cone (`CONE`, `GUARD_VIEW` in guard.rs) is drawn by `watched` in
  world.wgsl, from `Params::guard` (the first guard only); keep the two
  in step too.
- **Fading vertices** (UV y = 1, `Painter::fades`) take how clearly they
  are seen as alpha: people vanish out of sight instead of showing under
  the fog. Only for things on the blended material.
- **Three world materials**: ground (mode 0), things (1) and ghosts (2,
  `render::ghost_material`), which draw any mesh pale and see-through,
  unlit and unfogged.
- **Only a held flashlight shines**: `read_controls` clears `Controls::torch`
  unless the flashlight is in his hands, so everything that reads `torch`
  (the shader, the guard, sight and sound) follows. The robber's tools are
  `Part::Tool`, shown while held.
- **Thickets are hideouts** (`PropKind::is_hideout`): not solid, so he walks
  in, but placed like a solid prop and their tiles kept clear. In one
  (`Player::hideout`) a guard only goes on seeing him if he already did, or
  if he is in the same thicket.
- **Everything spawned for a map carries `WorldPart`.** F5 despawns all of
  them and builds the next map.
- **The doors and tiles textures are rewritten at run time**, copied from
  `DoorGrid` (`render::upload_doors`) and from `smash::Bank` as windows are
  smashed (`smash::redraw`), so they keep their data in the main world
  (`RenderAssetUsages::default()`); the others are render-world only and
  have no data to write. A smash also rebuilds what came from the map: the
  `Terrain`'s solids, the guard's `Walkable` and `Sight`, from `smash::Bank`,
  the map kept as it now stands. A shut door is a thin slab
  across its doorway in `trace`, opaque (glass for the entrance) times how
  shut it is. Doors never block movement: they open before he gets there.

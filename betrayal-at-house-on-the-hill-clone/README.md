```bash
trunk serve --open
```

First time only: `rustup target add wasm32-unknown-unknown && cargo install --locked trunk`

The art pipeline is documented in [SPRITES.md](SPRITES.md).

Sprites and fonts reach the game through texture atlases, packed on every build as listed in [assets/atlas.toml](assets/atlas.toml).

In the app, `R` shows a random room, the left and right arrows step through room types, and `Space` rerolls the current one.

## Previewing rooms

Generated room layouts can be printed as text, without the browser:

```bash
cargo run -p room-preview -- dining_room --count 3           # three instances of one room
cargo run -p room-preview -- crypt hedge_maze --seed 42      # several rooms, from a given seed
cargo run -p room-preview                                    # one of every room
```

Room ids, door counts and layout styles are in [data.toml](data.toml). `--count` uses consecutive seeds starting at `--seed` (default 1), so the same command prints the same rooms until the data or the generator changes.

In the output, `#` is wall, `D` door, `.` floor and `~` an impassable fill (inner wall, water, chasm or hedge). Capital letters are things that block movement, lower case ones do not; a legend follows each room.

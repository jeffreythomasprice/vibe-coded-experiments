```bash
trunk serve --open
```

First time only: `rustup target add wasm32-unknown-unknown && cargo install --locked trunk`

The art pipeline is documented in [SPRITES.md](SPRITES.md).

Sprites and fonts reach the game through texture atlases, packed on every build as listed in [assets/atlas.toml](assets/atlas.toml).

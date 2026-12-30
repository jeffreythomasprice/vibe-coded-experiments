```bash
trunk serve --open
```

First time only: `rustup target add wasm32-unknown-unknown && cargo install --locked trunk`

The art pipeline is documented in [SPRITES.md](SPRITES.md).

Sprites and fonts reach the game through texture atlases, packed on every build as listed in [assets/atlas.toml](assets/atlas.toml).

In the app, `R` shows a random room, the left and right arrows step through room types, and `Space` rerolls the current one.

## Simulating games

Whole games can be played without the browser, with players who move at random, from a haunt number or a scenario file:

```bash
cargo run --profile simulate -p simulate -- scenarios/mummy.toml
cargo run --profile simulate -p simulate -- --haunt 12 --players 4 --seed 7
```

See [SIMULATE.md](SIMULATE.md), which is also how to check that a change to a haunt still works.

## Previewing rooms

Generated room layouts can be printed as text, without the browser:

```bash
cargo run -p room-preview -- dining_room --count 3           # three instances of one room
cargo run -p room-preview -- crypt hedge_maze --seed 42      # several rooms, from a given seed
cargo run -p room-preview                                    # one of every room
```

Room ids, door counts and layout styles are in [data.toml](data.toml). `--count` uses consecutive seeds starting at `--seed` (default 1), so the same command prints the same rooms until the data or the generator changes.

In the output, `#` is wall, `D` door, `.` floor and `~` an impassable fill (inner wall, water, chasm or hedge). Capital letters are things that block movement, lower case ones do not; a legend follows each room.

## Build for release

```bash
trunk build --release   # output in dist/
```

## Deploy

The game is a static site: a private S3 bucket behind a CloudFront distribution at https://betrayal.jeffrey.lol, with its own `*.jeffrey.lol` ACM certificate and Route 53 alias records, all in `terraform/`. There is no server.

Needs `terraform` (1.11 or later), the `aws` CLI with a `personal` profile, and `trunk`, and the Terraform state bucket `jeffs-tfstate` must already exist (it is shared with the other projects).

```bash
./deploy.sh
```

`deploy.sh` does, in order:

1. `terraform init` and `terraform apply` (it asks you to confirm if the infrastructure changed; the first run creates the bucket, certificate, distribution and DNS records, which takes a few minutes).
2. `trunk build --release`.
3. Uploads `dist/` to the bucket. The hashed JS and wasm are cached for a year (the wasm gets `application/wasm`); `index.html` and `atlas/` keep their names between builds, so they are `no-cache`. Files no longer in `dist/` are deleted from the bucket.
4. Invalidates the CloudFront cache.

`AWS_PROFILE` (default `personal`) and `AWS_REGION` (default `us-east-1`) can be exported beforehand to override. To change the infrastructure alone, run `terraform -chdir=terraform apply`.

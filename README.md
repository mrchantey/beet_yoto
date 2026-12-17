# beet_yoto

Build Yoto Make Your Own cards from the command line. A downstream of [beet](https://github.com/mrchantey/beet), depended on by path: this package's own beet binary (`just cli`) is the stock runner plus `YotoPlugin`, serving `main.bsx`.

A card is a directory holding a `card.toml` that lists its tracks, and an `audio/` folder with one file per track named by track number, ie `01.m4a`.

```mermaid
flowchart TD
    A[card.toml] -->|just cli fetch| B[audio/NN.m4a via yt-dlp]
    B -->|just cli push| C[upload and transcode each track, set the cover]
    C --> D[POST /content, card_id written back to card.toml]
    D --> E[Yoto app: playlist > Link to a card]
```

## Setup

1. Clone this repo beside a checkout of [beet](https://github.com/mrchantey/beet), ie `~/me/beet` and `~/me/beet_yoto`.
2. `just cli login` signs in through the browser with the public Yoto client declared on `<YotoAccount>` in `main.bsx`. The session is sealed to this machine's age identity in beet's user secret store (`YOTO_OAUTH`) and refreshed as it lapses. To use your own client, create a public client on the [Yoto developer dashboard](https://yoto.dev), register `http://127.0.0.1:8787/oauth/callback` as its redirect url, and set its id on `<YotoAccount>`.
3. `fetch` needs [yt-dlp](https://github.com/yt-dlp/yt-dlp) on the path.

## Usage

```sh
just cli fetch <card-dir>   # download the audio of each track with a `source`
just cli push <card-dir>    # upload, then create or update the playlist
just cli icons <query>      # search the public icons by title or tag
```

A push sends each track's sha256 first and Yoto skips the bytes it already holds, so pushing an edited card uploads only its new audio.

Card paths resolve against the workspace root, so cards kept in another repo set `BEET_WORKSPACE_ROOT` to their parent:

```sh
cd ~/me/beet_yoto && BEET_WORKSPACE_ROOT=~/my-cards cargo run --features=cli -- push my-card
```

The api cannot link a physical card, so the final step is in the Yoto app: open the playlist, choose Link to a card and insert the card in a player. Later pushes update the same playlist, so a linked card follows without relinking.

## card.toml

```toml
title = "Sing Along"
description = "Songs to sing along to"  # optional
cover = "https://example.com/a.png"     # optional, a url or a path relative to the card directory
icon = "Moon"                           # optional, the icon of tracks naming none
card_id = "..."                         # written by the first push

[[tracks]]
title = "Row Your Boat"
source = "https://example.com/row-your-boat"  # optional, any url yt-dlp can download
icon = "Sea Turtle"                           # optional
```

An icon is one of Yoto's public icons, named by its title or else a tag, case insensitive (`just cli icons turtle`), or by id as `yoto:#<media id>`. A track naming none takes the card's, else Yoto's generic Make Your Own icon. A card holds up to 100 tracks or 500MB.

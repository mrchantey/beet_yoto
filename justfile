# beet_yoto workflows.

# `rustfmt.toml` uses nightly-only options, pinned to match `../beet`.
fmt-toolchain := 'nightly-2026-07-02'

# List recipes.
default:
	@just --list

#     just cli --help
#
# This package's beet cli: the stock runner plus `YotoPlugin`, serving `main.bsx`.
cli *args:
	cargo run --features=cli -- {{args}}

# Format with the pinned nightly. Never `cargo fmt`.
fmt *args:
	cargo +{{ fmt-toolchain }} fmt -p beet_yoto {{ args }}

# The native suite.
test *args:
	cargo test {{args}}

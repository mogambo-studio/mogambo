# Fuzz corpus

Seeds for `tests/fuzz.rs`, kept for good. Every input that ever broke the
reader is added here, named for what it found:

- `negative-zero.json`: `-0` was read as the integer 0, losing its sign.
- `signed-hex-escape.json`: `\u+008` was accepted, because the standard
  library's hex parser allows a sign.

Both were found by comparing the reader with serde_json on millions of
inputs before serde_json was dropped (record 0015).

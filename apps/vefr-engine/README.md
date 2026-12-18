# Vefr engine

Vefr is Ratatoskr's original Rust page engine. `vefr-engine` owns HTML tokenization, a small CSS text-style subset,
relative URL resolution, form and image descriptors, and the bounded literal-script interpreter. Ratatoskr handles
HTTP(S), temporary cookies, image decoding, form submission and the `iced` window. The `vefr-engine` library is linked
into the `ratatoskr-browser` package; it is not a separate installed program.

This is an experimental engine, not an HTML5/CSS/ECMAScript implementation. General JavaScript, CSS layout, browser
storage and a web-content security sandbox remain open. See [the app README](../README.md) for current capabilities and
verification limits.

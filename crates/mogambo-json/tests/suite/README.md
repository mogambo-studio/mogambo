# JSONTestSuite

The `test_parsing` files of [JSONTestSuite](https://github.com/nst/JSONTestSuite)
by Nicolas Seriot, at commit `1ef36fa01286573e846ac449e8683f8833c5b26a`,
under the MIT licence in `LICENSE`. Two files over 100 kB that only test
deep nesting are left out; `MAX_DEPTH` is tested directly instead.

Files starting `y_` must be accepted, `n_` rejected, and `i_` are left to
the implementation; `tests/suite.rs` pins what mogambo-json does with each.

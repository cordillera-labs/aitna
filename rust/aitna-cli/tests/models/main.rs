//! The tests of ONE model each: that its mechanism runs clear, or that its sizes fit at each setting.
//!
//! They test the model and not the compiler, so no pull request that changes the compiler runs them. The daily run
//! (`conformance-daily.yml`) runs them all. `models.yml` runs those of a model that a pull request changes, and those
//! whose own text changes. A test of the COMPILER needs a small program of its own and goes into another file.
//!
//! The name of a file starts with the name of its model, because `tools/ci/models.py` finds the tests by it. A new file
//! needs a line below; `model_files.rs` fails without it.
//!
//! Run them in release: `cargo test --release -p aitna-cli --test models hexapod::`.

mod bombe_chest;
mod breakable_crate;
mod hexapod;
mod inlaid_table;
mod iris_hatch;
mod night_runner_showcase;
mod octopod_strider;
mod planetary_gearbox;
mod portal_harbor_crane;
mod solar_concentrator;
mod speedway;
mod stewart_platform;
mod strike_craft;

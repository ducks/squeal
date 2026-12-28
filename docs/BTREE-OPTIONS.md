# Reserve B-tree index slots using the selected fillfactor

Ordinary B-tree descriptors need durable build parameters for subsequent rebuilds.
Apply validated percentages on initial build and REINDEX, expose catalog settings and change future targets with ALTER INDEX.
The compact native directory uses reserved vector slots. Unique indexes remain outside the fillfactor support.

Run `cargo build --bin squeal && python3 tests/btree_options.py` against PostgreSQL 18.7.
Compare 17 build, alteration, descriptor and recovery observations.

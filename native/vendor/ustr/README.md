# ustr

This is ustr 1.1.0 from crates.io (BSD-2-Clause-Patent) with one change, and without its benches and test data. The table
of names starts small and grows as names come: 16,384 places and 256 KB for their letters (`INITIAL_CAPACITY` and
`INITIAL_ALLOC` in `src/stringcache.rs`), where the crate starts with 1,048,576 and 4 MB. Those took 9 MB of memory and
12.5 MB set aside in every program that names a property, with 300 names or 3,000; now 0.7 MB. Measured with each name
looked up 42 times, on one thread: 3,000 names 4.4-4.7 ms against 7.7-8.3; 200,000 names 1,669-1,757 against 1,657-1,675.

The crate and its documentation: https://github.com/anderslanglands/ustr

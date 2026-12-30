// Only the unit-test executable substitutes asset delivery. A binary built alongside it can share the GUI library.
#[cfg(all(test, feature = "native"))]
#[used]
// SAFETY: these are the platform startup sections. The function only writes an atomic before main.
#[cfg_attr(windows, unsafe(link_section = ".CRT$XCU"))]
#[cfg_attr(target_vendor = "apple", unsafe(link_section = "__DATA,__mod_init_func"))]
#[cfg_attr(not(any(windows, target_vendor = "apple")), unsafe(link_section = ".init_array"))]
static TEST_DELIVERY: extern "C" fn() = crate::engine::script_assets::use_test_delivery;

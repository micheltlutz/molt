#![no_main]

use libfuzzer_sys::fuzz_target;
use molt::core::url_policy::{is_blocked, is_blocked_in};
use molt::prelude::*;

fuzz_target!(|data: &str| {
    let stored = Attribute::new("href", data);
    let rendered = a().add_attribute(stored.clone()).render();
    if is_blocked(stored.key(), stored.value()) {
        assert!(
            rendered.contains("href=\"#\""),
            "blocked escaped href was not replaced: {rendered}"
        );
    }

    let raw = Attribute::raw("href", data);
    let raw_rendered = a().add_attribute(raw).render();
    if is_blocked("href", data) {
        assert!(
            raw_rendered.contains("href=\"#\""),
            "blocked raw href was not replaced: {raw_rendered}"
        );
    }

    // The checks that depend on the element parse the value themselves: a `srcset` and the
    // values of an SVG animation are decoded and split into items, and a `data:` URL in a
    // frame has its media type cut out. None of that is reached through `<a href>`.
    for (tag, key) in [
        ("img", "srcset"),
        ("animate", "values"),
        ("set", "to"),
        ("iframe", "src"),
        ("object", "data"),
    ] {
        let rendered = Element::new(tag)
            .add_attribute(Attribute::raw(key, data))
            .render();
        if is_blocked_in(tag, key, data) {
            let replaced = format!("{key}=\"#\"");
            assert!(
                rendered.contains(&replaced),
                "blocked {key} on <{tag}> was not replaced: {rendered}"
            );
        }
    }
});

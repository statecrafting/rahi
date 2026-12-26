//! The dynamic-client registration interval as a cell setting (spec 062).
//!
//! These drive the pure surface without a container (FR-003): the interval
//! rides [`DynamicClients`], defaults to one hour so an unset cell renders
//! exactly what spec 052 renders (B-1), is validated to a duration rauthy
//! reads exactly (B-2), binds only when registration is enabled (B-3), and a
//! sub-hour open interval is an observation, not a failure, on any origin
//! (B-4). Covers FR-004.

#![allow(clippy::expect_used)]

use std::collections::BTreeMap;

use rahi_idp::registration::{
    DynamicClients, ENV_REGISTRATION_INTERVAL, RAUTHY_RATE_LIMIT_REG, RAUTHY_RATE_LIMIT_REG_VAR,
    sub_hour_open_registration_notice,
};
use rahi_idp::{IdpConfig, Registration, Resource};
use rahi_types::Config;

const ORIGIN: &str = "https://cell.example.com";

/// Settings for this origin with the given interval, or the default when
/// `interval` is `None`.
fn settings(interval: Option<&str>) -> DynamicClients {
    let config = Config::from_env(&BTreeMap::from([("RAHI_PUBLIC_URL", ORIGIN)]))
        .expect("the fixture origin is a well formed public url");
    let idp = IdpConfig::derive(&config, "interval-fixture").expect("the identity derives");
    let resource = Resource::derive(&idp).expect("the resource derives");
    let base =
        DynamicClients::new(&resource, ["notes:write"], 600).expect("the base settings build");
    match interval {
        None => base,
        Some(raw) => base
            .with_reg_interval(raw)
            .expect("the interval is one rauthy can read"),
    }
}

/// The rendered value of [`RAUTHY_RATE_LIMIT_REG_VAR`], or `None` when the
/// mode renders no dynamic-client environment.
fn rendered_interval(mode: Registration, settings: &DynamicClients) -> Option<String> {
    mode.rauthy_env(settings)
        .into_iter()
        .find(|(key, _)| *key == RAUTHY_RATE_LIMIT_REG_VAR)
        .map(|(_, value)| value)
}

#[test]
fn an_unset_cell_renders_the_one_hour_default_byte_for_byte() {
    // B-1 / FR-001: the default is 1h, the one place the one-hour value lives.
    assert_eq!(RAUTHY_RATE_LIMIT_REG, "1h");
    assert_eq!(settings(None).reg_interval(), "1h");
    for mode in [Registration::Token, Registration::Open] {
        assert_eq!(
            rendered_interval(mode, &settings(None)).as_deref(),
            Some("1h"),
            "{} renders the default interval",
            mode.as_str()
        );
    }
}

#[test]
fn a_configured_interval_is_what_rauthy_is_given() {
    // FR-002: rauthy_env reads the interval from the settings, not a constant.
    for raw in ["10m", "30s", "2h", "90m", "1d", "1w", "1y", "45M", "3H"] {
        let rendered = rendered_interval(Registration::Open, &settings(Some(raw)));
        assert_eq!(rendered.as_deref(), Some(raw), "{raw:?} renders verbatim");
    }
}

#[test]
fn a_sub_hour_interval_on_a_public_open_origin_is_reported() {
    // B-4: an observation, naming the interval and the origin.
    let settings = settings(Some("10m"));
    let notice = sub_hour_open_registration_notice(
        Registration::Open,
        settings.reg_interval(),
        ORIGIN,
        true,
    )
    .expect("a sub-hour open interval on a public origin is reported");
    assert!(notice.contains("10m"), "names the interval: {notice}");
    assert!(notice.contains(ORIGIN), "names the origin: {notice}");
}

#[test]
fn an_hour_or_more_or_a_closed_registration_is_silent() {
    // B-4: one hour or more reports nothing; "60m" is exactly one hour.
    for raw in ["1h", "60m", "3600s", "2h", "1d"] {
        assert!(
            sub_hour_open_registration_notice(
                Registration::Open,
                settings(Some(raw)).reg_interval(),
                ORIGIN,
                true
            )
            .is_none(),
            "{raw:?} is one hour or more, so nothing is reported"
        );
    }
    let sub_hour = settings(Some("5m"));
    // Registration not open: nothing, whatever the interval (B-3, B-4).
    for mode in [Registration::Off, Registration::Token] {
        assert!(
            sub_hour_open_registration_notice(mode, sub_hour.reg_interval(), ORIGIN, true)
                .is_none(),
            "{} is not open, so nothing is reported",
            mode.as_str()
        );
    }
}

#[test]
fn a_sub_hour_open_interval_is_reported_on_a_non_public_origin_too() {
    // B-4 does not gate on a public origin; the flag only words the notice.
    let origin = "http://localhost:8080";
    let settings = settings(Some("5m"));
    let notice = sub_hour_open_registration_notice(
        Registration::Open,
        settings.reg_interval(),
        origin,
        false,
    )
    .expect("a sub-hour open interval is reported on any origin");
    assert!(notice.contains("5m"), "names the interval: {notice}");
    assert!(notice.contains(origin), "names the origin: {notice}");
    assert!(
        !notice.contains("public"),
        "does not call it public: {notice}"
    );
}

#[test]
fn the_env_var_sets_the_interval_unset_keeps_the_default_bad_is_refused() {
    // D-3: the operator surface is RAHI_IDP_REGISTRATION_INTERVAL, beside the
    // mode. Unset or empty keeps 1h; a good value is taken; a bad value is a
    // boot-time refusal naming the variable.
    let base = settings(None);
    let unset: BTreeMap<&str, &str> = BTreeMap::new();
    assert_eq!(
        base.clone()
            .with_reg_interval_from_env(&unset)
            .expect("an unset interval keeps the default")
            .reg_interval(),
        "1h"
    );
    let empty = BTreeMap::from([(ENV_REGISTRATION_INTERVAL, "   ")]);
    assert_eq!(
        base.clone()
            .with_reg_interval_from_env(&empty)
            .expect("an empty interval keeps the default")
            .reg_interval(),
        "1h"
    );
    let set = BTreeMap::from([(ENV_REGISTRATION_INTERVAL, " 10m ")]);
    assert_eq!(
        base.clone()
            .with_reg_interval_from_env(&set)
            .expect("a good interval is taken, trimmed")
            .reg_interval(),
        "10m"
    );
    let bad = BTreeMap::from([(ENV_REGISTRATION_INTERVAL, "nope")]);
    let err = base
        .with_reg_interval_from_env(&bad)
        .expect_err("a bad interval is refused at boot");
    let message = err.to_string();
    assert!(
        message.contains(ENV_REGISTRATION_INTERVAL) && message.contains("nope"),
        "the boot refusal names the variable and the value: {message}"
    );
    assert!(
        message.contains("in lower or upper case"),
        "the boot refusal names every unit it accepts: {message}"
    );
}

#[test]
fn the_setting_is_inert_when_registration_is_off() {
    // B-3: off renders no dynamic-client environment, so no interval at all.
    assert_eq!(
        rendered_interval(Registration::Off, &settings(Some("5m"))),
        None,
        "off renders no registration interval"
    );
}

#[test]
fn an_unrenderable_interval_is_refused_naming_the_value() {
    // B-2: a zero, empty, bare number, unknown unit, or out-of-range value is
    // refused at construction, with a message naming the value.
    let base = settings(None);
    for bad in [
        "",
        "0s",
        "0m",
        "60",
        "5",
        "1h ",
        " 1h",
        "+1h",
        "01h",
        "1.5h",
        "1x",
        "ms",
        "1ms",
        "h",
        "-1s",
        "4294967296s",
        "1hh",
    ] {
        let err = base
            .clone()
            .with_reg_interval(bad)
            .expect_err("an unrenderable interval is refused");
        let message = err.to_string();
        assert!(
            message.contains(&format!("{bad:?}")),
            "the error names the value {bad:?}: {message}"
        );
        assert!(
            message.contains("in lower or upper case"),
            "the error names every unit it accepts: {message}"
        );
    }
}

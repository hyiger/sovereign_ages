use sovereign_sim::data;

#[test]
fn data_validates() {
    match data::load(&data::embedded_sources()) {
        Ok(d) => {
            assert!(!d.units.is_empty());
            assert!(d.city_building().is_some());
        }
        Err(e) => panic!("data errors:\n{e}"),
    }
}

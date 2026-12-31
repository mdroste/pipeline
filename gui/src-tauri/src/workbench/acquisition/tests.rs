use super::*;

#[test]
fn a_doi_is_recognized_however_its_address_is_written() {
    for written in [
        "10.1257/AER.1",
        "doi: 10.1257/aer.1",
        "https://doi.org/10.1257/aer.1",
        "http://doi.org/10.1257/aer.1",
        "https://dx.doi.org/10.1257/aer.1",
        "http://dx.doi.org/10.1257/aer.1",
        " https://www.doi.org/10.1257/aer.1 ",
    ] {
        assert_eq!(normalize_doi(written).as_deref(), Some("10.1257/aer.1"));
    }
    for other in [
        "https://example.org/10.1257/aer.1",
        "10.1257",
        "minimum wages",
    ] {
        assert_eq!(normalize_doi(other), None, "{other}");
    }
}

#[test]
fn an_organization_is_listed_as_an_author_by_its_name() {
    let name = |entry: Value| author(&entry);
    assert_eq!(
        name(json!({"given":"Ana","family":"Diaz"})).unwrap(),
        "Ana Diaz"
    );
    assert_eq!(name(json!({"family":"Diaz"})).unwrap(), "Diaz");
    assert_eq!(name(json!({"name":"World Bank"})).unwrap(), "World Bank");
    assert_eq!(name(json!({"sequence":"first"})), None);
}

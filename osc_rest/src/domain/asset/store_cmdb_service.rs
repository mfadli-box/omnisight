use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Edc {
    pub bank_name: String,
    pub edc_model: String,
    pub connection_type: String,
    pub connect_target: String,
    pub mid_code: String,
    pub tid_code: String,
    #[serde(default = "active")]
    pub is_active: bool,
}

fn active() -> bool {
    true
}

fn field(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= limit
        && !value.chars().any(char::is_control)
}

impl Edc {
    pub fn valid(&self) -> bool {
        matches!(self.bank_name.as_str(), "BCA" | "Mandiri" | "BRI")
            && matches!(self.connection_type.as_str(), "LAN" | "H2H" | "Dial-up")
            && field(&self.edc_model, 50)
            && field(&self.connect_target, 20)
            && field(&self.mid_code, 50)
            && field(&self.tid_code, 50)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Display {
    pub brand: String,
    pub serial_number: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Signage {
    pub pc_brand: String,
    pub pc_serial_number: String,
    pub rental_status: String,
    pub displays: Vec<Display>,
}

impl Signage {
    pub fn valid(&self) -> bool {
        field(&self.pc_brand, 50)
            && field(&self.pc_serial_number, 100)
            && matches!(self.rental_status.as_str(), "YA" | "TIDAK")
            && self.displays.len() <= 2
            && self
                .displays
                .iter()
                .all(|tv| field(&tv.brand, 50) && field(&tv.serial_number, 100))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Edc,
    Digisign,
}

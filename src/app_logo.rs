pub fn app_logo_data() -> Option<eframe::egui::IconData> {
    #[cfg(has_app_logo)]
    {
        eframe::icon_data::from_png_bytes(include_bytes!("../installer_assets/Icon.png")).ok()
    }
    #[cfg(not(has_app_logo))]
    {
        None
    }
}

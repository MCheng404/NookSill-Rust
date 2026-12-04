//! Label order of the internal tray symbol table shared through memory.
//!
//! The table lives in a mapping owned by `nooksill-shm`; both the Dock side
//! that resolves the symbols and the injected side that consumes them read the
//! order from here so no Win32 crate has to be shared between them.

/// Labels in the order the shared RVA table stores them.
pub const LABELS: [&str; 19] = [
    // SystemTray.dll
    "OverflowXamlIslandManager::Show",
    "NotificationAreaOverflow::Measure",
    "IID IIconConfiguration",
    "vftable IconConfiguration",
    "IconConfiguration::get_DataModel",
    "IID INotificationAreaIconsDataModel",
    "vftable IconsDataModel",
    "IconsDataModel::get_UDKObject",
    "IID IIconContentViewModel",
    "vftable ImageIconContentViewModel",
    "IID IIconViewModel",
    "vftable IconViewModel",
    "IconViewModel::get_Configuration",
    // Windows.UI.Xaml.dll
    "IID IVisualTreeHelperStatics",
    "vftable VisualTreeHelper",
    "VisualTreeHelper::GetChildrenCount",
    "VisualTreeHelper::GetChild",
    "IID IFrameworkElement",
    "vftable FrameworkElement",
];

/// Index of the first label that belongs to `Windows.UI.Xaml.dll`.
pub const XAML_FIRST: usize = 13;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_labels_are_unique() {
        let mut sorted = LABELS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), LABELS.len());
    }

    #[test]
    fn the_hook_targets_come_first() {
        assert!(LABELS[0].ends_with("::Show"));
        assert!(LABELS[1].ends_with("::Measure"));
        assert!(XAML_FIRST < LABELS.len());
    }
}

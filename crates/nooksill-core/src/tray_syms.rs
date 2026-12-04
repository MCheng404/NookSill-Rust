//! Label order of the internal tray symbol table shared through memory.
//!
//! The table lives in a mapping owned by `nooksill-shm`; both the Dock side
//! that resolves the symbols and the injected side that consumes them read the
//! order from here so no Win32 crate has to be shared between them.

/// Labels in the order the shared RVA table stores them.
pub const LABELS: [&str; 10] = [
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
];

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
    }
}

//! Reading the entries of a property list, whose dictionaries and arrays `core-foundation` gives as bare pointers.
#![expect(
    unsafe_code,
    reason = "core-foundation has no safe way to read a dictionary or an array out of a property list"
)]

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::propertylist::CFPropertyList;
use core_foundation::string::CFString;

/// The text at `key` of the dictionary `list` is. `None` when it is no dictionary, or has no text there.
pub(crate) fn text(list: &CFPropertyList, key: &str) -> Option<String> {
    let text: CFString = entry(list, key)?.downcast()?;
    Some(text.to_string())
}

/// The texts in the array at `key` of the dictionary `list` is, in order. Empty when there is none.
pub(crate) fn texts(list: &CFPropertyList, key: &str) -> Vec<String> {
    let array: Option<CFArray> = entry(list, key).and_then(|entry| entry.downcast());
    array
        .iter()
        .flat_map(CFArray::iter)
        .filter_map(|element| {
            // SAFETY: the array is an entry of a property list, which holds Core Foundation objects and nothing else,
            // and it is held for the whole loop. The get rule retains the element for as long as it is held here.
            let element = unsafe { CFType::wrap_under_get_rule(*element) };
            element.downcast::<CFString>()
        })
        .map(|text| text.to_string())
        .collect()
}

fn entry(list: &CFPropertyList, key: &str) -> Option<CFType> {
    let dictionary: CFDictionary = list.downcast()?;
    let key = CFString::new(key);
    let value = dictionary.find(key.as_CFTypeRef())?;
    // SAFETY: a property list's dictionary holds Core Foundation objects and nothing else, and it is held here. The get
    // rule retains the value for as long as the result is held.
    Some(unsafe { CFType::wrap_under_get_rule(*value) })
}

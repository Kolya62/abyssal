// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hash maps and sets with a fast hash. The standard library's default hash
//! resists attackers who choose the keys, which costs 5 to 8 % of a
//! simulation tick; here the keys are ids and names of the player's own
//! content. The order of iteration is not random any more, but still
//! means nothing: nothing may depend on it.

/// A hash map with the fast hash (`HashMap::default()` makes an empty one).
pub type HashMap<K, V> = std::collections::HashMap<K, V, rustc_hash::FxBuildHasher>;

/// A hash set with the fast hash.
pub type HashSet<T> = std::collections::HashSet<T, rustc_hash::FxBuildHasher>;

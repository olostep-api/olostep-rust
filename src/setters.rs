//! Chainable setters for the optional fields of request types.
//!
//! `value` takes `impl Into<T>`, `number` takes `T` itself (so that a plain
//! literal such as `5` infers the integer type), `list` takes items of `T`,
//! `strings` takes items that convert into `String`, and `pairs` takes key
//! and value pairs.

macro_rules! setters {
    ($type:ident { $($field:ident: $kind:ident $value:ty),* $(,)? }) => {
        impl $type {
            $(setters!(@one $field $kind $value);)*
        }
    };
    (@one $field:ident value $value:ty) => {
        #[doc = concat!("Sets the `", stringify!($field), "` field.")]
        #[must_use]
        pub fn $field(mut self, value: impl Into<$value>) -> Self {
            self.$field = Some(value.into());
            self
        }
    };
    (@one $field:ident number $value:ty) => {
        #[doc = concat!("Sets the `", stringify!($field), "` field.")]
        #[must_use]
        pub fn $field(mut self, value: $value) -> Self {
            self.$field = Some(value);
            self
        }
    };
    (@one $field:ident list $value:ty) => {
        #[doc = concat!("Sets the `", stringify!($field), "` field.")]
        #[must_use]
        pub fn $field(mut self, values: impl IntoIterator<Item = $value>) -> Self {
            self.$field = Some(values.into_iter().collect());
            self
        }
    };
    (@one $field:ident strings $value:ty) => {
        #[doc = concat!("Sets the `", stringify!($field), "` field.")]
        #[must_use]
        pub fn $field<S: Into<String>>(mut self, values: impl IntoIterator<Item = S>) -> Self {
            self.$field = Some(values.into_iter().map(Into::into).collect());
            self
        }
    };
    (@one $field:ident pairs $value:ty) => {
        #[doc = concat!("Sets the `", stringify!($field), "` field from key and value pairs.")]
        #[must_use]
        pub fn $field<K: Into<String>, V: Into<String>>(
            mut self,
            pairs: impl IntoIterator<Item = (K, V)>,
        ) -> Self {
            self.$field = Some(pairs.into_iter().map(|(k, v)| (k.into(), v.into())).collect());
            self
        }
    };
}

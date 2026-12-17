// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What a field is **for**, so that the platform can fill it in.
//!
//! [`KeyboardType`](crate::KeyboardType) says which keys a field wants; it never says
//! what the field holds. That second thing is what a password manager and the platform's
//! autofill service read, and without it nothing happens — not loudly, just never: a
//! saved password is not offered on a sign-in screen, a code arriving by SMS is not
//! offered above the keyboard, an address is typed out by hand, and a password just
//! created is never saved, so the next sign-in fails.
//!
//! ```ignore
//! AutofillGroup::new(
//!     Flex::column()
//!         .child(TextField::new(&app.email).autofill([AutofillHint::Username, AutofillHint::Email]))
//!         .child(TextField::new(&app.password).autofill([AutofillHint::NewPassword])),
//! )
//! ```
//!
//! # A hint is a list, and a form is a group
//!
//! A field can legitimately be more than one thing — a sign-in box that takes an email
//! address is both the username and the email — so a field carries a **list** of hints,
//! in the order of how well each describes it.
//!
//! And a credential is a **pair**. A service that is shown a password with no username
//! beside it has nothing to save under, so the fields of one form are declared together:
//! [`AutofillGroup`] is what says which fields those are. A field outside any group
//! stands alone, which is right for a lone search box and wrong for a sign-in screen.
//!
//! # The names are Android's, and the tests are not
//!
//! Each hint carries the string Android's autofill service expects
//! ([`AutofillHint::android`]), and that mapping lives here rather than in the platform
//! layer — the same reasoning as [`crate::ime`]: a mapping only exercised on a device is
//! a mapping nobody checks, and the bridge's dex is checked in, so the Java side must
//! never have to change to learn a hint. It is handed strings and sets them on the
//! structure.
//!
//! The names are rarely the obvious ones — an email address is `emailAddress`, a person's
//! name is `personName`, a one-time code is `smsOTPCode` — which is exactly why a table
//! nobody can read off the constant's own name is worth writing down once.

use crate::widget::Widget;

/// What a field is for: what an autofill service should put in it, and what it should
/// learn from it when the form is submitted.
///
/// The catalogue is the useful part of the platform's, not all of it: what a sign-in, a
/// sign-up, an address and a card payment need. A hint the list does not carry is a hint
/// to add here, with its platform name and a test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AutofillHint {
    /// The account's name — an email address often plays this part as well.
    Username,
    /// A username being **created**, so that the service offers to save it rather than
    /// to fill it.
    NewUsername,
    /// An existing password, to be filled.
    Password,
    /// A password being **created**: never filled from what is saved, and offered for
    /// saving once the form is submitted.
    NewPassword,
    /// A one-time code, usually arriving by SMS. The platform offers it above the
    /// keyboard, which is what saves the reader leaving the application to go and read it.
    OneTimeCode,
    /// An email address.
    Email,
    /// A web address.
    Url,
    /// An instant-messaging address (a URL such as `xmpp:` or `sip:`).
    Impp,
    /// A person's whole name.
    Name,
    /// What comes before the name: "Dr", "Mrs".
    NamePrefix,
    /// The given (first) name alone.
    GivenName,
    /// The middle name or names.
    MiddleName,
    /// The middle name's initial.
    MiddleInitial,
    /// The family (last) name alone.
    FamilyName,
    /// What comes after the name: "Jr", "III".
    NameSuffix,
    /// A nickname or handle.
    Nickname,
    /// Gender identity, as free text.
    Gender,
    /// A whole date of birth.
    Birthday,
    /// The day of the month of the date of birth.
    BirthdayDay,
    /// The month of the date of birth.
    BirthdayMonth,
    /// The year of the date of birth.
    BirthdayYear,
    /// A preferred language, as a language tag (`fr`, `pt-BR`).
    Language,
    /// The address of a picture of the person.
    Photo,
    /// A job title.
    JobTitle,
    /// A company or organisation.
    OrganizationName,
    /// A whole telephone number, with its country code.
    TelephoneNumber,
    /// The country code of a telephone number (`+33` without the `+`).
    TelephoneNumberCountryCode,
    /// A telephone number without its country code.
    TelephoneNumberNational,
    /// The area code of a telephone number.
    TelephoneNumberAreaCode,
    /// A telephone number without its country and area codes.
    TelephoneNumberLocal,
    /// The first part of a local telephone number.
    TelephoneNumberLocalPrefix,
    /// The second part of a local telephone number.
    TelephoneNumberLocalSuffix,
    /// A telephone extension.
    TelephoneNumberExtension,
    /// This device's own telephone number.
    TelephoneNumberDevice,
    /// The street part of an address — the lines above the town.
    StreetAddress,
    /// A whole postal address in one field.
    PostalAddress,
    /// The first line of the street part of an address.
    StreetAddressLine1,
    /// The second line of the street part of an address.
    StreetAddressLine2,
    /// The third line of the street part of an address.
    StreetAddressLine3,
    /// The broadest part of an address under the country: a state, a province, a region.
    StreetAddressLevel1,
    /// The second part of an address under the country: a town or a city.
    StreetAddressLevel2,
    /// The third part of an address under the country, where an address has one.
    StreetAddressLevel3,
    /// The narrowest part of an address under the country, where an address has one.
    StreetAddressLevel4,
    /// A part of a town: a district, a neighbourhood.
    Sublocality,
    /// What extends an address beyond its street: an apartment, a suite, a floor.
    PostalAddressExtended,
    /// The extension of a postal code (the four digits after a US ZIP code).
    PostalAddressExtendedPostalCode,
    /// The postal code.
    PostalCode,
    /// The town or city.
    AddressCity,
    /// The state, region or county.
    AddressState,
    /// The town and the state together, in one field.
    AddressCityAndState,
    /// The country, by its name.
    CountryName,
    /// The country, by its ISO 3166 code (`FR`, `TG`).
    CountryCode,
    /// A place, as free text: a meeting place, a venue.
    Location,
    /// A payment card's number.
    CreditCardNumber,
    /// The whole name on a payment card.
    CreditCardName,
    /// The given name on a payment card.
    CreditCardGivenName,
    /// The middle name on a payment card.
    CreditCardMiddleName,
    /// The family name on a payment card.
    CreditCardFamilyName,
    /// Its expiry date, as one field.
    CreditCardExpirationDate,
    /// The day of its expiry date.
    CreditCardExpirationDay,
    /// The month of its expiry date.
    CreditCardExpirationMonth,
    /// The year of its expiry date.
    CreditCardExpirationYear,
    /// Its security code (CVC).
    CreditCardSecurityCode,
    /// Its kind: Visa, Mastercard...
    CreditCardType,
    /// The amount of a payment.
    TransactionAmount,
    /// The currency of a payment, as its ISO 4217 code (`EUR`, `XOF`).
    TransactionCurrency,
}

impl AutofillHint {
    /// Every hint, in the order they are declared: for a form builder offering them, and for
    /// the tests that must cover all of them.
    pub const ALL: [AutofillHint; 66] = [
        Self::Username,
        Self::NewUsername,
        Self::Password,
        Self::NewPassword,
        Self::OneTimeCode,
        Self::Email,
        Self::Url,
        Self::Impp,
        Self::Name,
        Self::NamePrefix,
        Self::GivenName,
        Self::MiddleName,
        Self::MiddleInitial,
        Self::FamilyName,
        Self::NameSuffix,
        Self::Nickname,
        Self::Gender,
        Self::Birthday,
        Self::BirthdayDay,
        Self::BirthdayMonth,
        Self::BirthdayYear,
        Self::Language,
        Self::Photo,
        Self::JobTitle,
        Self::OrganizationName,
        Self::TelephoneNumber,
        Self::TelephoneNumberCountryCode,
        Self::TelephoneNumberNational,
        Self::TelephoneNumberAreaCode,
        Self::TelephoneNumberLocal,
        Self::TelephoneNumberLocalPrefix,
        Self::TelephoneNumberLocalSuffix,
        Self::TelephoneNumberExtension,
        Self::TelephoneNumberDevice,
        Self::StreetAddress,
        Self::PostalAddress,
        Self::StreetAddressLine1,
        Self::StreetAddressLine2,
        Self::StreetAddressLine3,
        Self::StreetAddressLevel1,
        Self::StreetAddressLevel2,
        Self::StreetAddressLevel3,
        Self::StreetAddressLevel4,
        Self::Sublocality,
        Self::PostalAddressExtended,
        Self::PostalAddressExtendedPostalCode,
        Self::PostalCode,
        Self::AddressCity,
        Self::AddressState,
        Self::AddressCityAndState,
        Self::CountryName,
        Self::CountryCode,
        Self::Location,
        Self::CreditCardNumber,
        Self::CreditCardName,
        Self::CreditCardGivenName,
        Self::CreditCardMiddleName,
        Self::CreditCardFamilyName,
        Self::CreditCardExpirationDate,
        Self::CreditCardExpirationDay,
        Self::CreditCardExpirationMonth,
        Self::CreditCardExpirationYear,
        Self::CreditCardSecurityCode,
        Self::CreditCardType,
        Self::TransactionAmount,
        Self::TransactionCurrency,
    ];

    /// The string Android's autofill services expect for this hint.
    ///
    /// Several are not what the hint is called: `personName`, `emailAddress`,
    /// `phoneNumber`, `addressLocality` for a town, `addressRegion` for a state,
    /// `addressCountry` for a country, `smsOTPCode` for a one-time code. A hint Android names
    /// no constant for is handed over under its own name, which services match as text.
    pub const fn android(self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::NewUsername => "newUsername",
            Self::Password => "password",
            Self::NewPassword => "newPassword",
            Self::OneTimeCode => "smsOTPCode",
            Self::Email => "emailAddress",
            Self::Url => "url",
            Self::Impp => "impp",
            Self::Name => "personName",
            Self::NamePrefix => "personNamePrefix",
            Self::GivenName => "personGivenName",
            Self::MiddleName => "personMiddleName",
            Self::MiddleInitial => "personMiddleInitial",
            Self::FamilyName => "personFamilyName",
            Self::NameSuffix => "personNameSuffix",
            Self::Nickname => "nickname",
            Self::Gender => "gender",
            Self::Birthday => "birthDateFull",
            Self::BirthdayDay => "birthDateDay",
            Self::BirthdayMonth => "birthDateMonth",
            Self::BirthdayYear => "birthDateYear",
            Self::Language => "language",
            Self::Photo => "photo",
            Self::JobTitle => "jobTitle",
            Self::OrganizationName => "organizationName",
            Self::TelephoneNumber => "phoneNumber",
            Self::TelephoneNumberCountryCode => "phoneCountryCode",
            Self::TelephoneNumberNational => "phoneNational",
            Self::TelephoneNumberAreaCode => "telephoneNumberAreaCode",
            Self::TelephoneNumberLocal => "telephoneNumberLocal",
            Self::TelephoneNumberLocalPrefix => "telephoneNumberLocalPrefix",
            Self::TelephoneNumberLocalSuffix => "telephoneNumberLocalSuffix",
            Self::TelephoneNumberExtension => "telephoneNumberExtension",
            Self::TelephoneNumberDevice => "phoneNumberDevice",
            Self::StreetAddress => "streetAddress",
            Self::PostalAddress => "postalAddress",
            Self::StreetAddressLine1 => "streetAddressLine1",
            Self::StreetAddressLine2 => "streetAddressLine2",
            Self::StreetAddressLine3 => "streetAddressLine3",
            Self::StreetAddressLevel1 => "streetAddressLevel1",
            Self::StreetAddressLevel2 => "streetAddressLevel2",
            Self::StreetAddressLevel3 => "streetAddressLevel3",
            Self::StreetAddressLevel4 => "streetAddressLevel4",
            Self::Sublocality => "sublocality",
            Self::PostalAddressExtended => "extendedAddress",
            Self::PostalAddressExtendedPostalCode => "extendedPostalCode",
            Self::PostalCode => "postalCode",
            Self::AddressCity => "addressLocality",
            Self::AddressState => "addressRegion",
            Self::AddressCityAndState => "addressCityAndState",
            Self::CountryName => "addressCountry",
            Self::CountryCode => "countryCode",
            Self::Location => "location",
            Self::CreditCardNumber => "creditCardNumber",
            Self::CreditCardName => "creditCardName",
            Self::CreditCardGivenName => "creditCardGivenName",
            Self::CreditCardMiddleName => "creditCardMiddleName",
            Self::CreditCardFamilyName => "creditCardFamilyName",
            Self::CreditCardExpirationDate => "creditCardExpirationDate",
            Self::CreditCardExpirationDay => "creditCardExpirationDay",
            Self::CreditCardExpirationMonth => "creditCardExpirationMonth",
            Self::CreditCardExpirationYear => "creditCardExpirationYear",
            Self::CreditCardSecurityCode => "creditCardSecurityCode",
            Self::CreditCardType => "creditCardType",
            Self::TransactionAmount => "transactionAmount",
            Self::TransactionCurrency => "transactionCurrency",
        }
    }

    /// The `autocomplete` token a browser expects for this hint (milestone 810): the web
    /// editing element carries it, which is what makes a browser offer a saved address, a
    /// password, or a code that arrived by SMS. `None` where the HTML standard has no token
    /// for it; the field then takes its next hint's.
    ///
    /// ```
    /// use frus_widgets::AutofillHint;
    ///
    /// assert_eq!(AutofillHint::OneTimeCode.web(), Some("one-time-code"));
    /// assert_eq!(AutofillHint::Password.web(), Some("current-password"));
    /// assert_eq!(AutofillHint::Location.web(), None);
    /// ```
    pub const fn web(self) -> Option<&'static str> {
        match self {
            Self::Username => Some("username"),
            Self::NewUsername => Some("username"),
            Self::Password => Some("current-password"),
            Self::NewPassword => Some("new-password"),
            Self::OneTimeCode => Some("one-time-code"),
            Self::Email => Some("email"),
            Self::Url => Some("url"),
            Self::Impp => Some("impp"),
            Self::Name => Some("name"),
            Self::NamePrefix => Some("honorific-prefix"),
            Self::GivenName => Some("given-name"),
            Self::MiddleName => Some("additional-name"),
            Self::MiddleInitial => None,
            Self::FamilyName => Some("family-name"),
            Self::NameSuffix => Some("honorific-suffix"),
            Self::Nickname => Some("nickname"),
            Self::Gender => Some("sex"),
            Self::Birthday => Some("bday"),
            Self::BirthdayDay => Some("bday-day"),
            Self::BirthdayMonth => Some("bday-month"),
            Self::BirthdayYear => Some("bday-year"),
            Self::Language => Some("language"),
            Self::Photo => Some("photo"),
            Self::JobTitle => Some("organization-title"),
            Self::OrganizationName => Some("organization"),
            Self::TelephoneNumber => Some("tel"),
            Self::TelephoneNumberCountryCode => Some("tel-country-code"),
            Self::TelephoneNumberNational => Some("tel-national"),
            Self::TelephoneNumberAreaCode => Some("tel-area-code"),
            Self::TelephoneNumberLocal => Some("tel-local"),
            Self::TelephoneNumberLocalPrefix => Some("tel-local-prefix"),
            Self::TelephoneNumberLocalSuffix => Some("tel-local-suffix"),
            Self::TelephoneNumberExtension => Some("tel-extension"),
            Self::TelephoneNumberDevice => Some("tel"),
            Self::StreetAddress => Some("street-address"),
            Self::PostalAddress => Some("street-address"),
            Self::StreetAddressLine1 => Some("address-line1"),
            Self::StreetAddressLine2 => Some("address-line2"),
            Self::StreetAddressLine3 => Some("address-line3"),
            Self::StreetAddressLevel1 => Some("address-level1"),
            Self::StreetAddressLevel2 => Some("address-level2"),
            Self::StreetAddressLevel3 => Some("address-level3"),
            Self::StreetAddressLevel4 => Some("address-level4"),
            Self::Sublocality => None,
            Self::PostalAddressExtended => None,
            Self::PostalAddressExtendedPostalCode => None,
            Self::PostalCode => Some("postal-code"),
            Self::AddressCity => Some("address-level2"),
            Self::AddressState => Some("address-level1"),
            Self::AddressCityAndState => None,
            Self::CountryName => Some("country-name"),
            Self::CountryCode => Some("country"),
            Self::Location => None,
            Self::CreditCardNumber => Some("cc-number"),
            Self::CreditCardName => Some("cc-name"),
            Self::CreditCardGivenName => Some("cc-given-name"),
            Self::CreditCardMiddleName => Some("cc-additional-name"),
            Self::CreditCardFamilyName => Some("cc-family-name"),
            Self::CreditCardExpirationDate => Some("cc-exp"),
            Self::CreditCardExpirationDay => None,
            Self::CreditCardExpirationMonth => Some("cc-exp-month"),
            Self::CreditCardExpirationYear => Some("cc-exp-year"),
            Self::CreditCardSecurityCode => Some("cc-csc"),
            Self::CreditCardType => Some("cc-type"),
            Self::TransactionAmount => Some("transaction-amount"),
            Self::TransactionCurrency => Some("transaction-currency"),
        }
    }

    /// The name of the `UITextContentType` an iOS text field is given for this hint
    /// (milestone 810): `oneTimeCode` for a code that arrived by SMS, which is what puts the
    /// code above the keyboard. The payment card's parts and the date of birth are iOS 17's.
    /// `None` where iOS has no content type for it.
    ///
    /// The table is here so that it is written, read and tested once; frus has no iOS
    /// editing bridge yet to hand it to.
    ///
    /// ```
    /// use frus_widgets::AutofillHint;
    ///
    /// assert_eq!(AutofillHint::OneTimeCode.ios(), Some("oneTimeCode"));
    /// assert_eq!(AutofillHint::Gender.ios(), None);
    /// ```
    pub const fn ios(self) -> Option<&'static str> {
        match self {
            Self::Username => Some("username"),
            Self::NewUsername => Some("username"),
            Self::Password => Some("password"),
            Self::NewPassword => Some("newPassword"),
            Self::OneTimeCode => Some("oneTimeCode"),
            Self::Email => Some("emailAddress"),
            Self::Url => Some("URL"),
            Self::Impp => None,
            Self::Name => Some("name"),
            Self::NamePrefix => Some("namePrefix"),
            Self::GivenName => Some("givenName"),
            Self::MiddleName => Some("middleName"),
            Self::MiddleInitial => None,
            Self::FamilyName => Some("familyName"),
            Self::NameSuffix => Some("nameSuffix"),
            Self::Nickname => Some("nickname"),
            Self::Gender => None,
            Self::Birthday => Some("birthdate"),
            Self::BirthdayDay => Some("birthdateDay"),
            Self::BirthdayMonth => Some("birthdateMonth"),
            Self::BirthdayYear => Some("birthdateYear"),
            Self::Language => None,
            Self::Photo => None,
            Self::JobTitle => Some("jobTitle"),
            Self::OrganizationName => Some("organizationName"),
            Self::TelephoneNumber => Some("telephoneNumber"),
            Self::TelephoneNumberCountryCode => None,
            Self::TelephoneNumberNational => None,
            Self::TelephoneNumberAreaCode => None,
            Self::TelephoneNumberLocal => None,
            Self::TelephoneNumberLocalPrefix => None,
            Self::TelephoneNumberLocalSuffix => None,
            Self::TelephoneNumberExtension => None,
            Self::TelephoneNumberDevice => Some("telephoneNumber"),
            Self::StreetAddress => Some("streetAddressLine1"),
            Self::PostalAddress => Some("fullStreetAddress"),
            Self::StreetAddressLine1 => Some("streetAddressLine1"),
            Self::StreetAddressLine2 => Some("streetAddressLine2"),
            Self::StreetAddressLine3 => None,
            Self::StreetAddressLevel1 => Some("addressState"),
            Self::StreetAddressLevel2 => Some("addressCity"),
            Self::StreetAddressLevel3 => None,
            Self::StreetAddressLevel4 => None,
            Self::Sublocality => Some("sublocality"),
            Self::PostalAddressExtended => None,
            Self::PostalAddressExtendedPostalCode => None,
            Self::PostalCode => Some("postalCode"),
            Self::AddressCity => Some("addressCity"),
            Self::AddressState => Some("addressState"),
            Self::AddressCityAndState => Some("addressCityAndState"),
            Self::CountryName => Some("countryName"),
            Self::CountryCode => None,
            Self::Location => Some("location"),
            Self::CreditCardNumber => Some("creditCardNumber"),
            Self::CreditCardName => Some("creditCardName"),
            Self::CreditCardGivenName => Some("creditCardGivenName"),
            Self::CreditCardMiddleName => Some("creditCardMiddleName"),
            Self::CreditCardFamilyName => Some("creditCardFamilyName"),
            Self::CreditCardExpirationDate => Some("creditCardExpiration"),
            Self::CreditCardExpirationDay => None,
            Self::CreditCardExpirationMonth => Some("creditCardExpirationMonth"),
            Self::CreditCardExpirationYear => Some("creditCardExpirationYear"),
            Self::CreditCardSecurityCode => Some("creditCardSecurityCode"),
            Self::CreditCardType => Some("creditCardType"),
            Self::TransactionAmount => None,
            Self::TransactionCurrency => None,
        }
    }

    /// Is what this field holds a **secret**, so that it must never be shown in a
    /// screenshot of the structure, nor learned by a keyboard?
    ///
    /// The field's [`KeyboardType`](crate::KeyboardType) already stops the keyboard
    /// learning it; this is the same question asked of the *hint*, for the paths that
    /// only ever see one — reporting a value to the autofill service, above all.
    pub const fn is_secret(self) -> bool {
        matches!(self, Self::Password | Self::NewPassword | Self::OneTimeCode)
    }
}

/// The fields of **one form**, declared together so that the platform can fill them and
/// save them as a set.
///
/// A transparent wrapper: it changes nothing about how its subtree is laid out or
/// painted. What it does is answer, for every field inside it, *which form is this part
/// of* — and a password with no username beside it is a credential a service cannot save.
///
/// It is the reference's `AutofillGroup`.
pub struct AutofillGroup<Msg = crate::callback::Callback> {
    inner: Box<dyn Widget<Msg>>,
}

impl<Msg> AutofillGroup<Msg> {
    /// Declares `inner`'s fields to be one form.
    pub fn new(inner: impl Widget<Msg> + 'static) -> Self {
        Self {
            inner: Box::new(inner),
        }
    }

    /// A group is not a box: its child's own, unchanged.
    fn restyle(&self, base: frus_layout::Style) -> frus_layout::Style {
        base
    }
}

crate::transparent::forward_transparent!(AutofillGroup {
    /// The one thing it does: name itself as the form its fields belong to.
    fn autofill_group(&self) -> bool {
        true
    }
    /// Forwarded: the area's bar is the area's, whatever wraps it.
    fn area_toolbar(
        &self,
        context: crate::ToolbarContext,
    ) -> Option<Option<&dyn crate::widget::Widget<Msg>>> {
        self.inner.area_toolbar(context)
    }

    /// A form is not an identity: the child's key, if it has one.
    fn key(&self) -> Option<u64> {
        self.inner.key()
    }

    /// Forwarded, as for every transparent wrapper: a form is not a place, not a theme,
    /// and not a surface.
    fn positioned(&self) -> Option<crate::positioned::Positioning> {
        self.inner.positioned()
    }
    fn theme_override(
        &self,
        inherited: &crate::theme::Theme,
    ) -> Option<Box<crate::theme::Theme>> {
        self.inner.theme_override(inherited)
    }
    fn media_override(&self, inherited: crate::MediaQuery) -> Option<crate::MediaQuery> {
        self.inner.media_override(inherited)
    }
    fn scaffold_override(&self) -> Option<crate::ScaffoldInfo> {
        self.inner.scaffold_override()
    }
    fn scroll_behavior_override(&self) -> Option<crate::ScrollBehavior> {
        self.inner.scroll_behavior_override()
    }
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Container, TextField};

    const EVERY: [AutofillHint; 66] = AutofillHint::ALL;

    /// A hint whose platform name is wrong is a field the service silently declines to
    /// fill, so each one is written down and checked. The names that are **not** the
    /// hint's own are the ones worth the test: a service reading `email` or `name` fills
    /// nothing at all.
    #[test]
    fn each_hint_carries_the_platforms_own_name() {
        assert_eq!(AutofillHint::Email.android(), "emailAddress");
        assert_eq!(AutofillHint::Name.android(), "personName");
        assert_eq!(AutofillHint::GivenName.android(), "personGivenName");
        assert_eq!(AutofillHint::FamilyName.android(), "personFamilyName");
        assert_eq!(AutofillHint::TelephoneNumber.android(), "phoneNumber");
        assert_eq!(AutofillHint::OneTimeCode.android(), "smsOTPCode");
        assert_eq!(AutofillHint::AddressCity.android(), "addressLocality");
        assert_eq!(AutofillHint::AddressState.android(), "addressRegion");
        assert_eq!(AutofillHint::CountryName.android(), "addressCountry");
        // And the ones that are their own name are still named, so that adding a hint
        // without a mapping cannot pass by defaulting to something plausible.
        assert_eq!(AutofillHint::Username.android(), "username");
        assert_eq!(AutofillHint::NewPassword.android(), "newPassword");
    }

    /// No two hints may share a name — two fields carrying the same one is a form the
    /// service fills twice with the same value.
    #[test]
    fn no_two_hints_share_a_name() {
        let mut seen: Vec<&str> = EVERY.iter().map(|h| h.android()).collect();
        let count = seen.len();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), count, "a name is used twice");
        assert!(EVERY.iter().all(|h| !h.android().is_empty()));
    }

    /// The HTML standard's autofill field names, and the iOS content types, as their
    /// documentation lists them: a token outside these is one the platform ignores.
    #[test]
    fn web_and_ios_names_are_the_platforms_own() {
        const HTML: &[&str] = &[
            "name",
            "honorific-prefix",
            "given-name",
            "additional-name",
            "family-name",
            "honorific-suffix",
            "nickname",
            "username",
            "new-password",
            "current-password",
            "one-time-code",
            "organization-title",
            "organization",
            "street-address",
            "address-line1",
            "address-line2",
            "address-line3",
            "address-level4",
            "address-level3",
            "address-level2",
            "address-level1",
            "country",
            "country-name",
            "postal-code",
            "cc-name",
            "cc-given-name",
            "cc-additional-name",
            "cc-family-name",
            "cc-number",
            "cc-exp",
            "cc-exp-month",
            "cc-exp-year",
            "cc-csc",
            "cc-type",
            "transaction-currency",
            "transaction-amount",
            "language",
            "bday",
            "bday-day",
            "bday-month",
            "bday-year",
            "sex",
            "url",
            "photo",
            "tel",
            "tel-country-code",
            "tel-national",
            "tel-area-code",
            "tel-local",
            "tel-local-prefix",
            "tel-local-suffix",
            "tel-extension",
            "email",
            "impp",
        ];
        const IOS: &[&str] = &[
            "name",
            "namePrefix",
            "givenName",
            "middleName",
            "familyName",
            "nameSuffix",
            "nickname",
            "jobTitle",
            "organizationName",
            "location",
            "fullStreetAddress",
            "streetAddressLine1",
            "streetAddressLine2",
            "addressCity",
            "addressState",
            "addressCityAndState",
            "sublocality",
            "countryName",
            "postalCode",
            "telephoneNumber",
            "emailAddress",
            "URL",
            "creditCardNumber",
            "username",
            "password",
            "newPassword",
            "oneTimeCode",
            "creditCardExpiration",
            "creditCardExpirationMonth",
            "creditCardExpirationYear",
            "creditCardSecurityCode",
            "creditCardType",
            "creditCardName",
            "creditCardGivenName",
            "creditCardMiddleName",
            "creditCardFamilyName",
            "birthdate",
            "birthdateDay",
            "birthdateMonth",
            "birthdateYear",
        ];
        for hint in EVERY {
            if let Some(token) = hint.web() {
                assert!(HTML.contains(&token), "{hint:?}: {token}");
            }
            if let Some(name) = hint.ios() {
                assert!(IOS.contains(&name), "{hint:?}: {name}");
            }
        }
        // The ones whose names differ most between the platforms.
        assert_eq!(AutofillHint::Gender.web(), Some("sex"));
        assert_eq!(AutofillHint::JobTitle.web(), Some("organization-title"));
        assert_eq!(AutofillHint::Birthday.android(), "birthDateFull");
        assert_eq!(AutofillHint::Birthday.ios(), Some("birthdate"));
        assert_eq!(AutofillHint::CountryCode.web(), Some("country"));
        assert_eq!(
            AutofillHint::TelephoneNumberNational.android(),
            "phoneNational"
        );
        assert_eq!(
            AutofillHint::PostalAddressExtended.android(),
            "extendedAddress"
        );
        assert_eq!(AutofillHint::Url.ios(), Some("URL"));
        // Most hints reach the browser; the ones that cannot are few.
        let without = EVERY.iter().filter(|h| h.web().is_none()).count();
        assert_eq!(without, 7);
    }

    /// Every hint is listed once in `ALL`.
    #[test]
    fn all_lists_every_hint_once() {
        let mut seen = std::collections::HashSet::new();
        assert!(EVERY.iter().all(|h| seen.insert(*h)));
    }

    /// What must never be reported in the clear, nor learned: the passwords and the
    /// one-time code. An email address is not a secret, and treating it as one would
    /// stop a service ever offering it.
    #[test]
    fn the_secrets_are_the_passwords_and_the_code() {
        for hint in [
            AutofillHint::Password,
            AutofillHint::NewPassword,
            AutofillHint::OneTimeCode,
        ] {
            assert!(hint.is_secret(), "{hint:?}");
        }
        for hint in [
            AutofillHint::Username,
            AutofillHint::Email,
            AutofillHint::CreditCardNumber,
        ] {
            assert!(!hint.is_secret(), "{hint:?}");
        }
    }

    /// A group says what it is and delegates the rest; the fields inside keep their own
    /// hints, which is what the shell reads.
    #[test]
    fn a_group_names_itself_and_changes_nothing_else() {
        let field = TextField::<()>::new("someone@example.com")
            .autofill([AutofillHint::Username, AutofillHint::Email]);
        let group = AutofillGroup::new(Container::<()>::new().child(field));
        assert!(Widget::<()>::autofill_group(&group));
        assert_eq!(Widget::<()>::children(&group).len(), 1);
        // And nothing that is not a group answers that it is.
        assert!(!Widget::<()>::autofill_group(&Container::<()>::new()));
    }

    /// A wrapper that fuses with its field shares its identity, so it is the wrapper the
    /// shell asks what the field is for — and one that forgot to pass the question on
    /// would take the field out of every form without a word. `Responsive` is written by
    /// hand, and has already cost four silent bugs of exactly this kind.
    #[test]
    fn the_wrappers_that_fuse_with_a_field_pass_its_hints_on() {
        let field = || TextField::<()>::new("").autofill([AutofillHint::OneTimeCode]);
        let expected = [AutofillHint::OneTimeCode];
        let keyed = crate::Keyed::new(1, field());
        let responsive = crate::Responsive::new(crate::SizeClass::Compact).compact(field());
        let boxed: Box<dyn Widget<()>> = Box::new(field());
        assert_eq!(Widget::<()>::autofill_hints(&keyed), &expected);
        assert_eq!(Widget::<()>::autofill_hints(&responsive), &expected);
        assert_eq!(boxed.autofill_hints(), &expected);
        // And a group behind a selector, a key or a box is still a group.
        let grouped = crate::Responsive::new(crate::SizeClass::Compact)
            .compact(AutofillGroup::new(Container::<()>::new()));
        assert!(Widget::<()>::autofill_group(&grouped));
        let keyed = crate::Keyed::new(2, AutofillGroup::new(Container::<()>::new()));
        assert!(Widget::<()>::autofill_group(&keyed));
        let boxed: Box<dyn Widget<()>> = Box::new(AutofillGroup::new(Container::<()>::new()));
        assert!(boxed.autofill_group());
    }

    /// A field carries its hints in the order it was given them: the first is what the
    /// field mostly is, and a service that understands only one reads that one.
    #[test]
    fn a_field_keeps_the_hints_it_was_given_in_order() {
        let field =
            TextField::<()>::new("").autofill([AutofillHint::Username, AutofillHint::Email]);
        assert_eq!(
            Widget::<()>::autofill_hints(&field),
            &[AutofillHint::Username, AutofillHint::Email]
        );
        // A field nobody described carries none, and is not part of any structure.
        assert!(Widget::<()>::autofill_hints(&TextField::<()>::new("")).is_empty());
    }
}

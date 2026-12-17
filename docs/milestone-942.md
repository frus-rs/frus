# Milestone 942: the whole autofill vocabulary

Audit item T-41. The audit found autofill Android-only and its vocabulary thin. The first half
was out of date: since milestone 711 a text field on the web is edited through a real
`<input>`, whose `autocomplete` the field's first hint sets (milestone 810). The second half
stood: `AutofillHint` had 19 hints, enough for a sign-in, a name, an address and a card number,
not for a date of birth, a middle name, an address line by line, a telephone number in parts,
the name on a card or a payment.

## What changed

- **66 hints**, the reference's whole set: the sign-in four, `Email`, `Url`, `Impp`; a person
  (`Name`, `NamePrefix`, `GivenName`, `MiddleName`, `MiddleInitial`, `FamilyName`,
  `NameSuffix`, `Nickname`, `Gender`, `Birthday` and its day, month and year, `Language`,
  `Photo`, `JobTitle`, `OrganizationName`); a telephone number whole, national, by country
  code, area code, local parts and extension, and the device's own; an address as before,
  plus `StreetAddressLine1` to `3`, `StreetAddressLevel1` to `4`, `Sublocality`,
  `PostalAddressExtended` and its postal code, `AddressCityAndState`, `CountryCode`,
  `Location`; a payment card's name and its parts, expiry day, month and year, and type; a
  payment's amount and currency.
- `AutofillHint::ALL` lists them, and the enum is `#[non_exhaustive]`, so the next hint
  added breaks nobody.
- **Each platform's own name**, as before in one table read by every platform:
  - `android()`: the framework's and androidx's constants where they exist
    (`birthDateFull`, `personMiddleName`, `phoneNational`, `extendedAddress`...), and the
    hint's own name where Android names none, which services match as text, as the
    reference does.
  - `web()` now answers `Option`: the HTML standard's autofill tokens (`bday`, `sex`,
    `organization-title`, `tel-area-code`, `cc-given-name`, `transaction-amount`...), `None`
    for the seven it has no token for. A field with several hints gives the browser the first
    one it has a token for, instead of always the first.
  - `ios()` now answers `Option` too: the `UITextContentType` names, with iOS 17's for the
    card's parts and the date of birth; `None` where iOS has none.

## Checked

- Every web token is one of the HTML standard's autofill field names, every iOS name one of
  the content types; no two hints share an Android name; `ALL` holds each hint once.
- The names that differ most between platforms are pinned one by one.

## Not done

- Desktop autofill: Windows gives applications no autofill service to talk to; macOS and iOS
  need their editing bridges first (T-10, T-13, T-20).

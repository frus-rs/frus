# Taking input: fields, controls and forms

A control in frus shows a value that **your code** holds, and tells your code when the person
changes it. It does not keep a value of its own that you then have to read back: the state is
yours, and the control is how it is shown. That is what lets a form be checked, reset or filled
from anywhere.

## A text field

`TextField::new(value)` shows `value`; `on_input` is called with the new text at every key.
In a function component, the text lives in a `use_state`:

```rust
use frus::{component, Column, Text, TextField, Widget};

fn greeting() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let name = cx.use_state(String::new);
        let typed = name.clone();
        Box::new(
            Column::new()
                .spacing(12.0)
                .child(
                    TextField::new(name.get())
                        .label("Your name")
                        .on_input(move |text: String| typed.set(text)),
                )
                .child(Text::new(format!("Hello, {}", name.get()))),
        )
    }))
}
```

A field says what it is for, and the phone's keyboard follows: `.keyboard_type(KeyboardType::Email)`,
`.obscure(true)` for a password, `.prefix_icon(Icons::SEARCH)`, `.placeholder("…")`,
`.error("Enter an address")` under it, `.on_submit(..)` when the person presses Enter or the
keyboard's action key.

```rust
use frus::{component, Icons, KeyboardType, TextField, Widget};

fn email_field() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let email = cx.use_state(String::new);
        let typed = email.clone();
        let value = email.get();
        let mut field = TextField::new(&value)
            .label("Email")
            .keyboard_type(KeyboardType::Email)
            .prefix_icon(Icons::EMAIL)
            .on_input(move |text: String| typed.set(text));
        if !value.is_empty() && !value.contains('@') {
            field = field.error("Enter an address like name@example.com");
        }
        Box::new(field)
    }))
}
```

## When code writes the text: a controller

When something other than the keyboard changes the text — a "Clear" button, a suggestion that
fills the field — give the field a `TextEditingController`. What is typed lands in it, and what
the program writes appears in the field:

```rust
use frus::{component, Button, Column, Row, TextField, Widget};

fn message_box() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let message = cx.use_text_controller("");
        let (shout, clear) = (message.clone(), message.clone());
        Box::new(
            Column::new()
                .spacing(8.0)
                .child(TextField::new("").label("Message").controller(&message))
                .child(
                    Row::new()
                        .spacing(8.0)
                        .child(Button::new("Upper case").on_press(move || {
                            shout.set_text(shout.text().to_uppercase())
                        }))
                        .child(Button::new("Clear").on_press(move || clear.clear())),
                ),
        )
    }))
}
```

## Choices: checkbox, switch, radio, slider, dropdown

Each takes the current value and calls you with the new one. With a `StatefulWidget`, the
values are fields of the state, and `cx.handler(..)` turns "change this field" into the
control's callback:

```rust
use frus::{
    Align, Checkbox, Column, DropdownButton, RadioGroup, Slider, State, StateContext,
    StatefulWidget, Switch, Text, Widget,
};

const SIZES: [&str; 3] = ["Small", "Medium", "Large"];

struct Preferences;

#[derive(Default)]
struct PreferencesState {
    newsletter: bool,
    dark: bool,
    size: usize,
    volume: f32,
    country: usize,
    country_open: bool,
}

impl StatefulWidget for Preferences {
    type State = PreferencesState;
    fn create_state(&self) -> PreferencesState {
        PreferencesState { volume: 0.5, ..Default::default() }
    }
}

const COUNTRIES: [&str; 3] = ["Côte d'Ivoire", "Ghana", "Senegal"];

impl State for PreferencesState {
    type Widget = Preferences;

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let sizes = SIZES.iter().fold(
            RadioGroup::new(self.size, cx.handler(|s: &mut Self, i: usize| s.size = i)),
            |group, size| group.option(*size),
        );
        let country = DropdownButton::new(
            COUNTRIES[self.country],
            cx.callback(|s: &mut Self| s.country_open = !s.country_open),
        )
        .selected(self.country)
        .options(
            self.country_open,
            &COUNTRIES,
            cx.handler(|s: &mut Self, i: usize| {
                s.country = i;
                s.country_open = false;
            }),
        );

        Box::new(
            Column::new()
                .spacing(12.0)
                .cross_axis_alignment(Align::Start)
                .child(
                    Checkbox::new(self.newsletter)
                        .label("Send me the newsletter")
                        .on_toggle(cx.handler(|s: &mut Self, on: bool| s.newsletter = on)),
                )
                .child(
                    Switch::new(self.dark)
                        .on_toggle(cx.handler(|s: &mut Self, on: bool| s.dark = on)),
                )
                .child(sizes)
                .child(
                    Slider::new(self.volume)
                        .on_change(cx.handler(|s: &mut Self, v: f32| s.volume = v)),
                )
                .child(Text::new(format!("Volume {:.0}%", self.volume * 100.0)))
                .child(country),
        )
    }
}
```

The dropdown is controlled twice over: the state holds the choice **and** whether its list is
open. That is what lets a screen close it, or open it from a keyboard shortcut.

A control is turned off with `.enabled(false)`; it then looks disabled and ignores the person.
There are more: `RangeSlider`, `SegmentedButton`, `Rating`, `Stepper`, date and time pickers,
`Autocomplete`, `SearchBar`. The widget gallery (`frus-examples/widgets`) shows each one.

## A one-time code, a labelled field, a group

`OtpInput` is the row of boxes a code sent by SMS is typed into. Typing moves to the next box,
backspace to the one before, and a paste fills them all. It tells the platform it holds a
one-time code, so Android's autofill and the browser offer the code from the message, and a
phone shows its number keypad. `.on_completed` hears the edit that fills the last box:

```rust
use frus::{component, Field, OtpInput, Widget};

fn verify() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let code = cx.use_state(String::new);
        let wrong = cx.use_state(|| false);
        let (typed, done, refused) = (code.clone(), code.clone(), wrong.clone());
        let checked = wrong.clone();
        Box::new(
            Field::new(
                OtpInput::new(&code.get(), 6, move |c: String| {
                    typed.set(c);
                    refused.set(false);
                })
                .on_completed(move |c: String| {
                    checked.set(c != "123456");
                    done.set(c);
                })
                .groups([3, 3])
                .error(wrong.get()),
            )
            .label("Verification code")
            .description("We sent it to your phone.")
            .error(wrong.get().then(|| "That code is not right.".to_string())),
        )
    }))
}
```

`.masked(true)` shows dots, `.kind(OtpKind::Alphanumeric)` takes letters too, `.enabled(false)`
greys it out.

### The code from the SMS itself

Whether the autofill service or the keyboard offers the code is theirs to decide, and many
don't. With the `sms-code` feature, frus asks Android and Google Play services for the message,
and doesn't depend on them:

```toml
frus = { version = "0.9", features = ["sms-code"] }
```

- **By itself.** An `OtpInput`, or any field whose autofill hint is `OneTimeCode`, starts
  waiting when it takes the focus. When the SMS comes, Android asks the person whether to share
  it, and the code in it goes into the field, as an autofill service's value would.
  Without Google Play services it waits for an SMS that holds the application's hash instead,
  and nothing is asked. `frus::sms_code::set_automatic(false)` turns that off.
- **`sms_code::consent(sender)`** waits for the next SMS that holds a code, asks the person, and
  answers the message. With a sender, only that number's messages; with `None`, those of any
  number not in the contacts.
- **`sms_code::retrieve()`** answers the message with nothing shown, when it ends with the
  application's hash. `frus sms-hash` prints the hash of the debug key, `frus sms-hash --release`
  that of the release key, for the server that sends the codes; `sms_code::app_hash()` gives the
  installed application's own (the one to use when Google Play re-signs it). A phone without
  Google Play services answers it too, from Android 10.
- **`sms_code::token()`** needs no Google Play services, from Android 8. It gives a token made
  for this one request: send it to the server, which puts it anywhere in the SMS, and only your
  application receives that message.
- **`sms_code::app_token(prefixes)`** is the same with the application's hash as the token, from
  Android 10, for an SMS that starts with one of the prefixes.

```rust,ignore
// Start waiting before asking the server to send the code: the wait lasts five minutes.
let waiting = frus::sms_code::consent(None);
send_code_to(phone).await;
if let Some(code) = waiting.await?.code() {
    verify(code).await;
}
```

```rust,ignore
let waiting = frus::sms_code::token()?;
send_code_to(phone, waiting.token()).await;
if let Some(code) = waiting.message().await?.code() {
    verify(code).await;
}
```

`sms_code::supports(way)` says which of these work on the device. To keep Google's libraries out
of the package, take the `sms-token` feature instead of `sms-code`: everything above but
`consent` works, as Android itself provides it.

`sms_code::code_in(text)` is how frus finds a code in a message: the first run of 4 to 8 digits
on its own, or `123-456`. `frus build` and `frus run` put Google Play services' SMS library into
the package of an application with the feature; no permission is needed.

On the Web, `consent` and the field use the browser's WebOTP: Chromium browsers on Android, on a
page served over HTTPS. The last line of the SMS must name the site and the code:

```text
Your code is 123456.

@example.com #123456
```

The browser asks the person and gives the code alone, letters included. A page in a frame needs
the `otp-credentials` permission from the page around it.

Elsewhere every call answers `SmsCodeError::Unsupported`, and the field keeps what the platform
offers: another browser's `one-time-code` autofill, the iPhone's code above the keyboard.

`Field` puts a label, a description, an error and a required marker around any
control — a field, a dropdown, a group of radio buttons — and a screen reader reads its error out
when it appears.

`InputGroup` joins a field and what is attached to it into one bordered box: words, an icon, a
button. The box lights up as a whole while the field has the focus.

```rust
use frus::{button, component, Addon, Icons, InputGroup, TextField, Widget};

fn website() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let site = cx.use_state(String::new);
        let typed = site.clone();
        Box::new(
            InputGroup::new(
                TextField::new(&site.get()).on_input(move |text: String| typed.set(text)),
            )
            .leading(Addon::text("https://"))
            .trailing(Addon::icon(Icons::SEARCH))
            .trailing(Addon::widget(button("Go", || {}))),
        )
    }))
}
```

Every colour, size and type of these is the theme's: `theme.widgets.otp_input`,
`theme.widgets.field` and `theme.widgets.input_group`, and each widget's own builders win over
the theme.

## A form, checked

`frus::form` checks a set of values against rules and says what is wrong with each. It only
reads values: it works on whatever the state holds.

```rust
use frus::form::{Form, Rule};

fn sign_up(name: &str, email: &str, password: &str) -> Form {
    Form::new()
        .field("name", name, Rule::required("Enter your name"))
        .field(
            "email",
            email,
            Rule::all([
                Rule::required("Enter your email"),
                Rule::email("Enter a valid email address"),
            ]),
        )
        .field("password", password, Rule::min_len(8, "At least 8 characters"))
}

let form = sign_up("Ada", "ada@example", "short");
assert!(!form.is_valid());
assert_eq!(form.error("password"), Some("At least 8 characters"));
assert_eq!(form.first_invalid(), Some("email"));
```

A screen usually shows the errors only once the person has tried to send, and then moves the
focus to the first field that is wrong. Each field carries a key (`keyed`) so that
`host::focus(key)` can find it:

```rust
use frus::form::{Form, Rule};
use frus::{host, keyed, Button, Column, State, StateContext, StatefulWidget, TextField, Widget};

struct Login;

#[derive(Default)]
struct LoginState {
    email: String,
    password: String,
    submitted: bool,
}

impl LoginState {
    fn form(&self) -> Form {
        Form::new()
            .field("email", &self.email, Rule::email("Enter a valid email address"))
            .field("password", &self.password, Rule::required("Enter your password"))
    }

    fn submit(&mut self) {
        self.submitted = true;
        if let Some(first) = self.form().first_invalid() {
            host::focus(("login", first));
        }
    }
}

impl StatefulWidget for Login {
    type State = LoginState;
    fn create_state(&self) -> LoginState {
        LoginState::default()
    }
}

impl State for LoginState {
    type Widget = Login;

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let form = self.form();
        let error = |key| if self.submitted { form.error(key) } else { None };

        let mut email = TextField::new(&self.email)
            .label("Email")
            .on_input(cx.handler(|s: &mut Self, t: String| s.email = t));
        if let Some(message) = error("email") {
            email = email.error(message);
        }
        let mut password = TextField::new(&self.password)
            .label("Password")
            .obscure(true)
            .on_input(cx.handler(|s: &mut Self, t: String| s.password = t));
        if let Some(message) = error("password") {
            password = password.error(message);
        }

        Box::new(
            Column::new()
                .spacing(12.0)
                .child(keyed(("login", "email"), email))
                .child(keyed(("login", "password"), password))
                .child(Button::new("Sign in").on_press(cx.callback(LoginState::submit))),
        )
    }
}
```

The checking is a plain function of the state, so it is tested without a screen — see
[Testing](testing.md). Sending the form to a server is an `async` handler: see
[Talking to a server](network.md).

### Rules of your own, and fields that depend on each other

`Rule::new` turns any check into a rule. `matches` compares a field with one declared before it,
and `field_with` hands a check the fields already declared. `errors()` lists every message, in
order, for an `ErrorSummary` at the head of the form:

```rust
use frus::form::{Form, Rule};
use frus::ErrorSummary;

let no_spaces = Rule::new(|v: &str| v.contains(' ').then(|| "No spaces".to_string()));

let form = Form::new()
    .field("user", "ada lovelace", Rule::all([Rule::required("Required"), no_spaces]))
    .field("password", "correct horse", Rule::min_len(8, "At least 8 characters"))
    .matches("confirm", "correct hose", "password", "The passwords differ")
    .field("start", "2026-03-01", Rule::required("Required"))
    .field_with("end", "2026-01-01", |end, form| {
        (Some(end) < form.value("start")).then(|| "Ends before it starts".to_string())
    });

assert_eq!(form.error("user"), Some("No spaces"));
assert_eq!(form.error("confirm"), Some("The passwords differ"));
assert_eq!(form.error("end"), Some("Ends before it starts"));
let summary: ErrorSummary = ErrorSummary::new(form.errors().into_iter().map(|(_, message)| message));
assert!(!summary.is_empty());
```

`ErrorSummary::links` makes each line a button, to focus the field it is about.

### Helping the person fill it in

A field can say what it holds, so that the keyboard, the system's autofill and password
managers help; it can also refuse characters as they are typed:

```rust
use frus::{
    AutofillGroup, AutofillHint, Capitalization, Column, KeyboardType, TextField, TextInputAction,
};

let address: AutofillGroup = AutofillGroup::new(
    Column::new()
        .spacing(12.0)
        .child(
            TextField::new("")
                .label("Full name")
                .autofill([AutofillHint::Name])
                .capitalization(Capitalization::Words)
                .action(TextInputAction::Next), // the keyboard's key moves to the next field
        )
        .child(
            TextField::new("")
                .label("Postcode")
                .autofill([AutofillHint::PostalCode])
                .input_filter(|c| c.is_ascii_alphanumeric().then(|| c.to_ascii_uppercase()))
                .max_length(8),
        )
        .child(
            TextField::new("")
                .label("Phone")
                .keyboard_type(KeyboardType::Phone)
                .autofill([AutofillHint::TelephoneNumber])
                .helper("We call only about the delivery"),
        )
        .child(TextField::new("").label("Quantity").digits_only()),
);
# let _ = address;
```

`AutofillGroup` tells the system the fields are one form, so it fills them together. On Android
the autofill service offers them; on the web the hints become the input's `autocomplete`.

`AutofillHint` names what the platforms know how to fill: a sign-in (`Username`, `Password`,
`NewPassword`, `OneTimeCode`), a person (`Name` and its parts, `Birthday`, `Gender`,
`JobTitle`...), a telephone number whole or in parts, an address by lines or by levels, a
payment card and a payment (`TransactionAmount`, `TransactionCurrency`): 66 in all,
`AutofillHint::ALL`. A field may carry several, best first; on the web it takes the first one
the browser has a token for.

## A form in steps

`StepForm` asks a long form one step at a time: a progress at the top, Back and Next, a review
at the end. Each step validates with the same `Form` rules, and **Next is refused** while the
step is invalid. The answers live in a `StepFormState` the application keeps:

```rust
use frus::form::{Form, Rule};
use frus::{
    Callback, FormStep, State, StateContext, StatefulWidget, StateHandle, StepForm, StepFormState,
    Text, TextField, Widget,
};

struct Survey;
#[derive(Default)]
struct SurveyState {
    form: StepFormState,
    sent: Option<StepFormState>,
}

impl StatefulWidget for Survey {
    type State = SurveyState;
    fn create_state(&self) -> SurveyState {
        SurveyState::default()
    }
}

/// A field bound to the answer `key`, showing its error once Next has refused it.
fn field(handle: &StateHandle<SurveyState>, form: &StepFormState, key: &'static str) -> TextField {
    let handle = handle.clone();
    let field = TextField::new(form.answer(key)).label(key).on_input(move |text: String| {
        let handle = handle.clone();
        Callback::new(move || {
            let text = text.clone();
            handle.set_state(|s| s.form = s.form.with_answer(key, text))
        })
    });
    match form.error(key) {
        Some(error) => field.error(error),
        None => field,
    }
}

impl State for SurveyState {
    type Widget = Survey;
    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let handle = cx.handle();
        Box::new(
            StepForm::new(&self.form, cx.handler(|s: &mut Self, next: StepFormState| s.form = next))
                .step(
                    FormStep::new("About you", move |form: &StepFormState| field(&handle, form, "name"))
                        .validate(|form| {
                            Form::new().field("name", form.answer("name"), Rule::required("Enter your name"))
                        }),
                )
                .step(FormStep::new("Anything else?", |_| Text::new("Nothing more to ask.")).optional())
                .summary(|form: &StepFormState| Text::new(format!("Name: {}", form.answer("name"))))
                .on_complete(cx.handler(|s: &mut Self, done: StepFormState| s.sent = Some(done))),
        )
    }
}
# let _ = Survey;
```

`FormStep::check` validates what involves several answers at once; `.optional()` offers Skip;
`StepForm::progress` chooses numbered steps, a bar or dots (by default, numbered steps on a wide
window and a bar on a phone).

## The mouse wheel, kept by a widget

A map or a scene zooms with the wheel, and the page around it must not scroll meanwhile. A
`Listener` hears the wheel with `on_wheel`, and its answer says who gets it:

```rust
use frus::{Container, Listener, EventAnswer};

#[derive(Clone)]
enum Msg {
    Zoom { by: f32, x: f32, y: f32 },
}

let map: Listener<Msg> = Listener::new(Container::new().width(300.0).height(200.0), |_| None)
    .on_wheel(|wheel| {
        // Zoom with Ctrl (Command on a Mac), and let the page scroll without it.
        if !wheel.modifiers.primary() {
            return EventAnswer::Pass;
        }
        EventAnswer::KeepWith(Msg::Zoom {
            by: (-wheel.delta.y / 400.0).exp(),
            x: wheel.local.x,
            y: wheel.local.y,
        })
    });
```

- `Keep` and `KeepWith(message)` keep the wheel: nothing else moves. `Pass` and
  `PassWith(message)` leave it to the next listener, then to the page. A plain `Option` works
  too: `Some(message)` keeps, `None` passes.
- `delta` is in logical pixels, positive down and to the right. A notch of an ordinary wheel is 40
  pixels; `precise` is true for a touchpad, which sends many small steps.
- The innermost wins, as for a finger. A list inside the listener that has something to scroll
  takes the wheel first, and so does an `InteractiveViewer`.
- `Keep` sends no message, so nothing is built again: right for a `GpuPass` that reads its camera
  and its version by itself (see [shaders.md](shaders.md)). Call `frus::request_frame()` after
  changing them.

## Two fingers: pinch, turn, carry

`GestureDetector` hears two fingers with `on_scale_start`, `on_scale_update` and `on_scale_end`,
beside the drag of one finger:

```rust
use frus::{Container, GestureDetector};

#[derive(Clone)]
enum Msg {
    Moved { x: f32, y: f32 },
    Shaped { zoom: f32, turn: f32, x: f32, y: f32 },
    Thrown { x: f32, y: f32 },
}

let photo: GestureDetector<Msg> =
    GestureDetector::new(Container::new().width(300.0).height(300.0))
        .on_pan_update(|_, by| Msg::Moved { x: by.x, y: by.y })
        .on_scale_update(|now| Msg::Shaped {
            zoom: now.scale,
            turn: now.rotation,
            x: now.delta.x,
            y: now.delta.y,
        })
        .on_scale_end(|end| Msg::Thrown { x: end.velocity.x, y: end.velocity.y });
# let _ = photo;
```

- `scale` and `rotation` (radians, clockwise) are counted from the start of the gesture. `focal` is
  the point between the fingers, in the detector's coordinates: zoom and turn about it. `delta` is
  how far that point moved since the last update.
- Two fingers take over from the tap or the drag the first had begun, which sends its end. They do
  not take a list that is already scrolling, nor a slider. Fingers may come and go: one lifted
  leaves the other carrying, with `pointers` at 1, and the end comes with the last.
- `InteractiveViewer` zooms and moves under two fingers by itself. The innermost of the two that
  holds both fingers has them.
- On a computer the same gesture comes at the pointer, from a touchpad's pinch and from the wheel
  with Ctrl held, and on macOS from its turn too. A `Listener` that keeps the wheel has it first.
- For a gesture of your own, a `Listener` hears every finger by itself: `event.pointer` is 0 for
  the mouse and 1, 2 and so on for the fingers.

## The other buttons of the mouse

`GestureDetector` is dragged with any button, each with a drag of its own. On a map, the main button
carries and the right one turns:

```rust
use frus::{Container, GestureDetector, PanEvent, PointerButton};

#[derive(Clone)]
enum Msg {
    Carry(PanEvent),
    Turn(PanEvent),
    Menu,
    Reset,
}

let map: GestureDetector<Msg> =
    GestureDetector::new(Container::new().width(300.0).height(300.0))
        .on_button_pan(PointerButton::Primary, Msg::Carry)
        .on_button_pan(PointerButton::Secondary, Msg::Turn)
        .on_secondary_tap(Msg::Menu)
        .on_button_tap(PointerButton::Middle, Msg::Reset);
# let _ = map;
```

- A `PanEvent` is the start, with where the button went down, then each movement, then the end with
  the speed it was let go at.
- A right click opens its menu as the button goes down. Over something the right button drags, the
  menu waits for the button to lift, and a drag opens none.
- For a gesture of your own, a `Listener` hears the buttons it asks for with `.buttons(...)`, and the
  main one alone without it: `event.button` is the one that went down or up, `event.buttons` those
  still held, `event.modifiers` the keys held.
- In a browser, the two side buttons also go back and forward in the page's history, and on Android
  they are also the system's Back and Forward.
- On Android, a mouse or a touchpad plugged into a tablet or a phone is a mouse as on a desktop: it
  hovers, its wheel turns and its pointer takes the shape a widget asks for. A pen hovers too.

## The mouse taken whole

To turn a 3D camera, a mouse must go on moving when its pointer would have met the edge of the
screen. `PointerCapture` hides the pointer and says how far the mouse itself went:

```rust
use frus::{Container, PointerButton, PointerCapture};

#[derive(Clone)]
enum Msg {
    Turn { x: f32, y: f32 },
    Playing(bool),
}

fn scene(playing: bool) -> PointerCapture<Msg> {
    PointerCapture::new(Container::new().width(300.0).height(200.0))
        // A first-person view: for as long as the application says so.
        .active(playing)
        // An orbiting camera: while the right button is dragged.
        .while_held(PointerButton::Secondary)
        .on_move(|motion| Msg::Turn { x: motion.delta.x, y: motion.delta.y })
        .on_change(Msg::Playing)
}
```

- `while_held` starts once the mouse has moved a few pixels, so a right click still opens its menu. The
  pointer comes back where it was.
- While the mouse is captured, its buttons go to `on_button` and its wheel to `on_wheel`, and nothing
  else on the screen hears them. The keys go on as before: give a way out of `active` with one.
- The person can always take the pointer back: by leaving the window, and in a browser with Escape.
  `on_change` is then told `false`. If `active` stays true, a click on the widget captures it again.
  A dialog opened over the widget also gives the pointer back, until it closes.
- It works through a remote desktop to a Windows machine too, as long as the program that shows the far
  screen moves the pointer when asked. Otherwise the movements stop at the edge of the screen.
- A browser captures the mouse only after a click or a key in the page. On Android it takes Android 8,
  and a finger goes on as before. iOS refuses for now: `active` is told `false`, and a button held
  still sends its movements, up to the edge of the screen.

## Keys that are held

A shortcut needs a key to go down. Something that moves for as long as a key is held needs to know
that it came up. `KeyboardListener::events` hears both:

```rust
use frus::{Container, EventAnswer, KeyEventKind, KeyboardListener, PhysicalKey};

#[derive(Clone)]
enum Msg {
    Walk(bool),
}

let scene: KeyboardListener<Msg> =
    KeyboardListener::events(Container::new().width(300.0).height(200.0), |event| {
        if event.physical != Some(PhysicalKey::KeyW) {
            return EventAnswer::Pass;
        }
        match event.kind {
            KeyEventKind::Down => EventAnswer::KeepWith(Msg::Walk(true)),
            KeyEventKind::Repeat => EventAnswer::Keep,
            KeyEventKind::Up => EventAnswer::KeepWith(Msg::Walk(false)),
        }
    });
# let _ = scene;
```

- `physical` is the key's place, whatever the layout writes there: `KeyW` is above `S` on every
  keyboard, and types a `z` on a French one. `key` is what the layout writes, for a key that is meant
  for its letter. Shift and Control by themselves have a `physical` and no `key`.
- The listener hears the keys while the focus is inside it, or nowhere. Put a `Focus` in it when the
  page has other things to focus. A letter typed in a focused text field is the field's.
- The release comes to whoever heard the press, even if the focus has moved. When the window loses
  the keyboard, every key held comes up.
- To move at each frame, ask which keys are down: `frus::key_held(PhysicalKey::KeyW)`,
  `frus::keys_held()` and `frus::modifiers_held()`, in `tick` for instance. Start the animation on
  the press and end it when no key is held, so that nothing is drawn meanwhile.

## Keyboard shortcuts

`Shortcuts` binds a key to an intent and `Actions` says what the intent does. Write the key with
`.primary()` for the platform's own modifier: one binding is Cmd+S on a Mac (in a browser on a
Mac too) and Ctrl+S everywhere else.

```rust
use frus::{Actions, Callback, Intent, KeyStroke, ShortcutKey, Shortcuts, Text, TextField, column};

const SAVE: Intent = Intent("save");

let save = Callback::new(|| println!("saved"));
let screen = Actions::new(
    Shortcuts::new(column![Text::new("Draft"), TextField::new("")])
        .bind(KeyStroke::new(ShortcutKey::Char('s')).primary(), SAVE)
        // The fields' own keys can be moved or switched off below this point.
        .bind(KeyStroke::new(ShortcutKey::Char('d')).primary(), Intent::SELECT_ALL)
        .bind(KeyStroke::new(ShortcutKey::Char('a')).primary(), Intent::DO_NOTHING),
)
.action(SAVE, save);
# let _ = screen;
```

A text field and a selection area answer `Intent::COPY`, `CUT`, `PASTE`, `SELECT_ALL`, `UNDO` and
`REDO` themselves, on the keys `default_editing_shortcuts(platform)` lists: the primary modifier
with C, X, V, A and Z, Shift+Z for Redo, and Ctrl+Y as well off Apple keyboards. A binding of
yours on one of those keys wins; bound to `Intent::DO_NOTHING`, the key does nothing at all.

## Game controllers

`frus::gamepad` reads the pads plugged into or paired with the device. A game that reads its
input once a frame asks where everything is now:

```rust
use frus::gamepad::{self, Axis, Button};

for pad in gamepad::gamepads() {
    if let Some(state) = gamepad::state(pad.id) {
        let run = (state.axis(Axis::LeftX), state.axis(Axis::LeftY));
        let jump = state.pressed(Button::South);
        let brake = state.value(Button::LeftTrigger);
        # let _ = (run, jump, brake);
    }
}
```

A menu that only cares about what changes watches the events instead:

```rust,no_run
use frus::gamepad::{self, Button, EventKind};

# async fn menu() {
let mut pads = gamepad::watch();
while let Ok(event) = pads.next().await {
    match event.kind {
        EventKind::Connected => println!("{} joined", event.gamepad),
        EventKind::Pressed(Button::DpadDown) => { /* next item */ }
        EventKind::Pressed(Button::South) => { /* choose it */ }
        _ => {}
    }
}
# }
```

Every pad has one layout. The face buttons are named by where they sit (`South` is the bottom
one, whatever is printed on it); there are two bumpers, two analog triggers, select and start,
the two stick clicks, the four directions and the maker's button in the middle. Sticks read from -1 to 1 with
right and up positive, and a small dead zone keeps a worn stick at rest on 0. A trigger reads from 0 to 1
and counts as pressed from half way.

The pads are read only while somebody asks: a watch reads them 125 times a second until it is
dropped. Windows reads the pads the system knows as gamepads (Xbox pads and the many that speak
XInput), Linux reads the kernel's gamepad devices directly, and the web reads the browser's
Gamepad API. A browser shows a pad to the page only after one of its buttons is pressed, and
only on https or localhost. Android, iOS and macOS answer `GamepadError::Unsupported` for now.

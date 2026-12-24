# Milestone 1001: following a light or dark switch while the window is in front

An application that follows the system (`ThemeMode::System`, the default) changes its
theme when the system switches between light and dark. Until now, frus read the system's
setting only when the window came back: on resume, and when it got the focus again. A
switch made with the window in front was missed. That happens when the user flips dark
mode from a quick setting that does not take the focus, when the system switches at
sunset, or on the web when the browser follows the operating system. The application kept
the old theme until it next lost and regained the focus.

## What changed

- **`WindowEvent::ThemeChanged` is handled.** The shell sets the platform's brightness
  from it, marks the build dirty and asks for a frame. `MediaQuery::platform_brightness`
  is rebuilt with the new value, and the application's theme crosses to the matching one
  with its usual animation.
- **One path for every reading.** The reading on focus and resume, Android's
  configuration change and the new event all go through one function,
  `platform_brightness_changed`, so they cannot disagree.
- **`Application::on_platform_brightness(brightness)`** is a new hook, called once per
  switch. It is for what the application keeps outside the widget tree, such as a map
  style or a native view's colours. The first reading at startup is where the system
  started, not a switch, so it is not reported. The same value reported twice is reported
  once.

## Where the event comes from

winit sends `ThemeChanged` on Windows, macOS and the web. On the web it follows the
`prefers-color-scheme` media query. Android does not send it: there, the night setting is
a configuration change that the manifests already declare (milestone 755), and the shell
reads it on that change. On iOS, X11 and Wayland, winit does not send it, and the reading
when the window comes back remains the way a switch is seen.

## Testing

The test driver has `system_brightness(brightness)`, which reports the system's setting as
the event does. The test `a_system_switch_to_dark_rethemes_the_running_application`
starts light, switches to dark and back, and checks the theme the application builds with
and the switches the hook hears.

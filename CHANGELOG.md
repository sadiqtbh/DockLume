# Changelog / Cambios

Each release lists its changes in English and in Spanish. The release workflow
copies the section of the version being published into the release notes.

Cada versión lista sus cambios en inglés y en español. El flujo de publicación
copia la sección de la versión que se publica a las notas de la versión.

## [Unreleased]

## [1.1.6] — 2026-12-24

### Added
- Six clock styles for the Dynamic Island: Flip cards, Week row, Aurora, Hollow hour, Minute ruler and Light and bold.
- "Island size" in the island's right-click menu, from 70 % to 160 %. It is the same size as in Settings.
- Six lyric styles for the Dynamic Island: Spotlight, Glass pill, Neon vapor, Fade type, Spring pop and Marker.
- Settings shows every clock style as a live picture, in your island's colours, and every lyric style moving when you point at it.
- An island size card in Settings: the island at its real size, Compact, Normal, Large and Extra large, a slider and the percentage.
- Weather coordinates can be pasted together, as "23.81, 90.41".

### Changed
- Docklume starts with Windows from its first run, without opening Settings. Turning it off in Settings is kept.
- Lyrics in Dynamic Island are smaller, with more room around them: on the pill, in the Lyrics tab and in the side panel.
- The six new lyric styles move on springs that look the same at any refresh rate, and a finished line fades out in its own style.
- Copying something shows a small glass note under the island, and the island keeps showing what it was showing.
- Strip mode is a small bar of glass with its own light and shadow. A fine line in it follows the song, the focus timer or a running job, and it opens and closes in one even sweep.
- The Dynamic Island page in Settings is in four tabs, and "Show minimized windows" is on the Dock page.
- Notifications show once: while the Dynamic Island shows them, Windows' own pop-ups are hidden by default. Turn this off in Settings, Dynamic Island, Notifications. Windows' security and system alerts always appear.
- A notification on the island has the app's icon and name, the title and up to two lines of text. It opens slowly, its words fade in and out, and several in a row take turns.
- Numbers in Settings say what they count: %, px or seconds.

### Fixed
- Custom taskbar icons no longer disappear after a lock, sleep or an Explorer restart, and they appear even when Windows is slow to sign in.
- Custom taskbar icons follow their buttons sooner, are sharp at 125, 150 and 175 % scale, and cannot be left half written.
- Updating with the installer keeps the start at sign-in. A lost or outdated start-up entry is repaired.
- At sign-in, the dock waits for the graphics and for Explorer instead of closing, and pinned Store apps are no longer dropped.
- The Animation speed setting also applies to the Windows taskbar.
- The dock no longer comes back magnified, or stuck on screen with auto-hide on, after a full-screen app. The launch bounce lands before it ends.
- A new monitor's taskbar is hidden too.
- Settings are safe from a power cut while they are being saved.
- Holding Ctrl over the island to see through it ends when the key is released.
- The island no longer closes on a PC without Bluetooth support in Windows.
- Shadow number, Side day and Sun & moon are easy to read on a light island.
- The island's outline is smooth at every size and scale, and its shadow is no longer cut off at the bottom of the screen.
- Nothing shows outside the island, or stays behind on screen, while it opens and closes.
- Focus Timer in the island's menu works. "Identify song" and "Pin lyrics as first tab" are only listed when they can work.
- Expand on hover and the performance pill are one setting in Settings and in the island's menu.
- The island stays when everything under "What the island shows" is off.
- "Restore defaults" and "Reset this page" also reset the island's menu, the animation speed and hidden Windows pop-ups.
- Weather says so when it has no place to show.
- Brightness works in the Dynamic Island on laptops: the pill shows when you press the brightness keys, and the Brightness page with its slider is there.
- New Display page in the Dynamic Island: a frosted glass slider with soft ivory light, a glass rail for Night, Indoor, Day and Max, and a Night Light button. With several screens, click the name to choose which one to set. The brightness pill matches it.
- Live previews in Settings: a sample email opens and closes on the island under Notifications, with Replay and a Test on island button that plays it on the real island. The Content tab and the Windows taskbar page have previews too.
- The Side Dock can go on any edge (bottom, top, left or right) and has its own size, gap from the edge, magnification, auto-hide, running indicators, bounce and animation speed. At the bottom it sits above the Windows taskbar. It works beside the dock and beside the Windows taskbar.
- "Reset this page" on the Dock and Windows taskbar pages also puts the Side Dock back to its defaults. Its apps stay.
- The brightness pill slides up into place from below and fades in when the brightness changes.
- Taskbar height on the Windows taskbar page: Small, Normal or Large, using Windows' own taskbar size setting (Windows 11 22H2 or later). Windows default puts back the size it had before, and so does uninstalling.
- Clock style cards in Settings come to life when you point at them, like the lyric styles.
- Settings says so when Windows' Do not disturb keeps notifications off the island, with a button to show them anyway.
- Notifications reach the island sooner, and Docklume reads Windows' list less often.
- Hide Windows pop-ups also covers apps that send their first notification later, and hands pop-ups back to Windows while the island is hidden or not running.
- A change made while the island was reading its settings is no longer lost.
- An open Settings window follows changes made in the dock and in the island, so a later change there does not undo them.

### Removed
- The Clock switch for the island, which did nothing.
- Leftovers of the old Recycle Bin in the dock, which still checked every drive in the background.

### Añadido
- Seis estilos de reloj para Dynamic Island: Flip cards, Week row, Aurora, Hollow hour, Minute ruler y Light and bold.
- «Island size» en el menú contextual de la isla, del 70 % al 160 %. Es el mismo tamaño que en Ajustes.
- Seis estilos de letra para Dynamic Island: Spotlight, Glass pill, Neon vapor, Fade type, Spring pop y Marker.
- Ajustes muestra cada estilo de reloj con una imagen en vivo, con los colores de tu isla, y cada estilo de letra en movimiento al señalarlo.
- Una tarjeta para el tamaño de la isla: la isla a tamaño real, Compact, Normal, Large y Extra large, un control deslizante y el porcentaje.
- Las coordenadas del tiempo se pueden pegar juntas, como «23.81, 90.41».

### Cambiado
- Docklume se abre con Windows desde la primera vez, sin mostrar Ajustes. Si lo desactivas en Ajustes, se respeta.
- La letra en Dynamic Island es más pequeña y tiene más aire: en la píldora, en la pestaña Letra y en el panel lateral.
- Los seis estilos nuevos se mueven con muelles que se ven igual a cualquier frecuencia de pantalla, y cada línea se desvanece en su propio estilo.
- Al copiar algo aparece una pequeña nota de cristal bajo la isla, que sigue mostrando lo que mostraba.
- El modo Strip es una pequeña barra de cristal con luz y sombra propias. Una línea fina sigue la canción, el temporizador o una tarea en curso, y se abre y se cierra en un solo movimiento.
- La página Dynamic Island de Ajustes tiene cuatro pestañas, y «Show minimized windows» está en la página Dock.
- Cada notificación aparece una sola vez: mientras Dynamic Island las muestra, los avisos de Windows se ocultan por defecto. Se puede desactivar en Ajustes, Dynamic Island, Notifications. Los avisos de seguridad y del sistema siempre aparecen.
- Una notificación en la isla tiene el icono y el nombre de la app, el título y hasta dos líneas de texto. Se abre despacio, sus palabras aparecen y se desvanecen con suavidad, y varias seguidas se turnan.
- Los números de Ajustes dicen qué miden: %, px o segundos.

### Corregido
- Los iconos personalizados de la barra de tareas ya no desaparecen tras bloquear, suspender o reiniciar el Explorador, y aparecen aunque Windows tarde en iniciar sesión.
- Siguen antes a sus botones, se ven nítidos al 125, 150 y 175 % y no pueden quedar a medio escribir.
- Actualizar con el instalador conserva el inicio con Windows. Una entrada de inicio perdida o antigua se repara.
- Al iniciar sesión, el dock espera a los gráficos y al Explorador en vez de cerrarse, y ya no se pierden las apps de la Store fijadas.
- La velocidad de animación también se aplica a la barra de tareas de Windows.
- El dock ya no vuelve ampliado, ni se queda visible con la ocultación automática, tras una app a pantalla completa. El rebote al abrir termina en el suelo.
- La barra de tareas de un monitor nuevo también se oculta.
- Un corte de luz al guardar ya no daña los ajustes.
- Mantener Ctrl sobre la isla para ver a través de ella termina al soltar la tecla.
- La isla ya no se cierra en un PC sin compatibilidad con Bluetooth en Windows.
- Shadow number, Side day y Sun & moon se leen bien en una isla clara.
- El contorno de la isla es suave en cualquier tamaño y escala, y su sombra ya no se corta en la parte inferior de la pantalla.
- Nada asoma fuera de la isla, ni se queda en pantalla, mientras se abre y se cierra.
- Focus Timer funciona en el menú de la isla. «Identify song» y «Pin lyrics as first tab» solo aparecen cuando pueden funcionar.
- Abrir al pasar el puntero y la píldora de rendimiento son un único ajuste en Ajustes y en el menú de la isla.
- La isla se queda aunque todo lo de «What the island shows» esté desactivado.
- «Restore defaults» y «Reset this page» también restablecen el menú de la isla, la velocidad de animación y los avisos de Windows ocultos.
- El tiempo avisa cuando no tiene un lugar que mostrar.
- El brillo funciona en Dynamic Island en los portátiles: la píldora aparece al pulsar las teclas de brillo, y está la página Brightness con su control deslizante.
- Nueva página Display en Dynamic Island: un control deslizante de cristal esmerilado con luz marfil suave, una barra de cristal para Night, Indoor, Day y Max, y un botón de luz nocturna. Con varias pantallas, haz clic en el nombre para elegir cuál ajustar. La píldora de brillo va a juego.
- Vistas previas en Ajustes: un correo de ejemplo se abre y se cierra en la isla en Notifications, con Replay y un botón Test on island que lo muestra en la isla real. La pestaña Content y la página Windows taskbar también tienen vista previa.
- Ajustes avisa cuando No molestar de Windows impide que las notificaciones lleguen a la isla, con un botón para mostrarlas igualmente.
- Las notificaciones llegan antes a la isla, y Docklume lee la lista de Windows con menos frecuencia.
- Ocultar los avisos de Windows también incluye las apps que envían su primera notificación más tarde, y los devuelve a Windows mientras la isla está oculta o cerrada.
- Ya no se pierde un cambio hecho mientras la isla leía sus ajustes.
- Una ventana de Ajustes abierta sigue los cambios hechos en el dock y en la isla, y un cambio posterior ya no los deshace.

### Eliminado
- El interruptor Clock de la isla, que no hacía nada.
- Restos de la antigua papelera del dock, que aún revisaba cada unidad en segundo plano.

## [1.1.4] — 2026-12-13

### Added
- Six clock styles for the Dynamic Island: Split time, Side day, Shadow number, Orbit dial, Sun & moon and Dot matrix.
- "Hide time while music plays": the whole island shows the song, with the next lyric line under the current one.
- Eight lyric styles: Gradient flow, Soft glow, Moving capsule, Wave, Roll up, Zoom focus, Underline trail and Fade drift.
- Clock and lyric choices in Settings, on the Dynamic Island page.
- The Side Dock works with the Windows taskbar.

### Añadido
- Seis estilos de reloj para Dynamic Island.
- «Ocultar la hora mientras suena música», con la siguiente línea de la letra debajo.
- Ocho estilos nuevos de letra.
- El dock lateral funciona con la barra de tareas de Windows.

### Fixed
- Lyrics stay closer to the music.
- Custom icons no longer slip under the Windows taskbar.

### Corregido
- La letra sigue mejor a la música.
- Los iconos personalizados ya no quedan debajo de la barra de tareas de Windows.

## [1.1.3] — 2026-12-12

### Added
- The Dynamic Island right-click menu follows the island colour theme, with macOS-style icon tiles.
- Brightness page in the Dynamic Island, next to the calendar: a large slider, the percentage and 25/50/75/100 buttons, for laptop screens and monitors that support DDC/CI.
- Custom icons now stay on the Windows taskbar, at rest and while magnified, Microsoft Store apps included.
- Windows taskbar "Magnify on hover" now moves like the dock's, and can be set as low as 105%.

### Añadido
- El menú contextual de Dynamic Island sigue el tema de color de la isla, con iconos al estilo macOS.
- Brillo para monitores de sobremesa: un icono de sol junto al reloj abre un control para cada monitor compatible con DDC/CI.
- El aumento en la barra de tareas de Windows se mueve como el del dock y se puede bajar hasta 105 %.

### Changed
- Settings redesigned in Windows 11 Fluent style: layered icons, macOS-style window buttons with a blue selected tab, picture pickers for the dock position, island position and appearance.
- Dock and desktop-clock right-click menus show icons.
- Ethernet uses the same clear icon style as Wi-Fi.
- "Magnified size" changes only the hover effect, never the resting icons.

### Fixed
- Installer temporary files no longer stay in recent apps, and dead pins are removed from the side dock too.
- If the dock stops because of a fault, it now starts again (at most 3 times in 10 minutes) and records the reason in crash.log.
- An open Settings window no longer undoes changes made from the desktop clock's or the dock's own menu.
- The desktop clock stays on screen after a resolution or monitor change.

### Corregido
- Los archivos temporales de instaladores ya no se quedan en apps recientes, y el dock lateral también quita los iconos muertos.
- Si el dock se detiene por un fallo, vuelve a arrancar (como máximo 3 veces en 10 minutos) y anota el motivo en crash.log.
- La ventana de Ajustes abierta ya no deshace los cambios hechos desde el menú del reloj o del dock.
- El reloj de escritorio sigue en pantalla después de cambiar la resolución o el monitor.

## [1.1.2] — 2026-12-04

### Added
- Settings › Desktop clock: a clock widget on the desktop in four styles (Digital, Flip tiles, Analog, Rings), with size, opacity, accent color, 12/24-hour time, seconds and position lock.
- Settings › Dock › "Show on screen": Dock + Island, Dock only, Island only, or Windows taskbar.
- Settings › Windows taskbar: keep Windows' own taskbar, with custom icons on pinned desktop apps and hover magnification.
- Settings › Dynamic Island: "Wi-Fi signal", "Live battery", "Live network speed" and "Hide when idle" (all off by default).
- A "Battery" item in the dock's system tray (only on a PC with a battery).
- App Icons also lists apps pinned to the Windows taskbar.

### Fixed
- The brightness slider in Quick Settings now appears on laptops.

### Añadido
- Ajustes › Desktop clock: un reloj en el escritorio con cuatro estilos (Digital, Flip tiles, Analog, Rings), con tamaño, opacidad, color, hora de 12 o 24 horas, segundos y bloqueo de posición.
- Ajustes › Dock › «Show on screen»: dock e isla, solo el dock, solo la isla o la barra de tareas de Windows.
- Ajustes › Windows taskbar: conservar la barra de tareas de Windows, con iconos personalizados en las apps de escritorio ancladas y ampliación al pasar el puntero.
- Ajustes › Dynamic Island: «Wi-Fi signal», «Live battery», «Live network speed» y «Hide when idle» (desactivados al principio).
- Un icono de batería en la bandeja del dock (solo en equipos con batería).
- App Icons también muestra las apps ancladas a la barra de Windows.

### Corregido
- El control de brillo de Configuración rápida ya aparece en los portátiles.

## [1.1.0] — first public release

### Fixed
- Dropping files on a dock app now works for Microsoft Store apps and for minimized-window thumbnails too, whether or not the app is open. Store apps are activated for the files the way Explorer's "Open with" does. Paths that end in a backslash (a whole drive) no longer swallow the files after them, and text or links dragged from a browser are no longer handed to an app as if they were files.
- The collapsed Dynamic Island stays readable at small sizes: below about 12 px on screen, the clock and weather grow back (up to 40 %), turn bold and are drawn fully opaque; the pill widens to fit.
- Files dropped on a folder are copied, not moved, when they come from a different network share.
- Installing a new version over an old one with the installer keeps "Open Docklume at login" and the Start menu pin. Your settings, pinned apps and custom icons were already kept.

### Notifications
- Real-time: Docklume watches Windows' notification database and reads the list the moment it changes, so new notifications reach the island and the bell list right away, and a notification dismissed in Windows disappears from Docklume at once (the 1.5 s check stays as a safety net).
- New option, Settings › Dynamic Island › Notifications › "Hide Windows pop-ups" (off by default): while the island shows notifications, Windows' own pop-up banners are turned off per app, so each notification appears once, the Docklume way. They still collect in Windows' notification center. Windows security and system alerts are never hidden. Every app's previous setting is saved and put back when the option is turned off, when Docklume quits, and by the watchdog if Docklume stops unexpectedly.

### Look and feel
- Notification banners on the Dynamic Island are smaller and calmer, closer to macOS: a 300 × 48 pill with the app icon, its name and one line, without the red badge (was 360 × 58).
- Volume changes show a macOS-style HUD on the island: a speaker that follows the level (muted, low, medium, high) and a thin bar that fills smoothly, without the device name or number.
- Custom app icons are drawn as big as the apps' own icons: empty space around the artwork (about 10 % on each side in macOS-style icons) is trimmed and the artwork is centred with a small, fixed margin.
- New Settings › Dock › "Animation speed" (Slower – Faster, 100 = the macOS feel) for magnification, hiding and the window animation.

### Stability
- The Dynamic Island restarts by itself if it stops unexpectedly (up to 5 times in 10 minutes).

### Security
- Clipboard notices skip anything marked private by password managers (ExcludeClipboardContentFromMonitorProcessing, Clipboard Viewer Ignore, CanIncludeInClipboardHistory = 0), so a copied password is never shown on screen.
- The Dynamic Island accepts notification banners only from the dock that started it, so another program cannot post fake ones.
- The weather request has timeouts and a 1 MB size limit, so a stalled server can no longer hang the weather thread.

### Changed
- Settings › Dock starts with Quick setup: Balanced, Compact, Minimal and Large & clear presets, each with a small preview and an Undo. Rarely needed options fold under "More options"; search still finds them. Clearer hints for auto-hide, the window animation, minimized windows and the island size.
- The contact address everywhere (About, installer, package) is hello@docklume.click. Version 1.1.0 (Store package 1.1.0.0), the first public release.

### Also in 1.1.0 (from the unreleased 0.2.x test builds)

### Added
- A short, soft glow (two gentle pulses, about 1.4 s) around the Dynamic Island when a notification arrives (Settings → Notifications → Glow on the Dynamic Island; on by default).
- The dock's notification bell glows briefly when a notification arrives (Glow notification bell; on by default). Bursts glow once per app every 10 seconds, and nothing glows during Do not disturb, Focus or full-screen apps.
- Notification banners show the sending app's own logo, falling back to its program icon.
- Quick Settings always has a Wi-Fi tile with the network and signal, and a Bluetooth panel that lists paired devices with Connect / Disconnect for audio devices.
- "Website" and "Send feedback / Report a problem" in Settings › About and in the dock's right-click menu. Feedback opens your mail app addressed to hello@docklume.click with the version filled in.
- Indicator opacity slider (10–100 %, default 100 %) for the main dock and the Side Dock; the indicator stays a single solid colour.

### Changed
- Notifications from every app are shown; none are filtered out.
- The open-app indicator is one solid colour, without the outline of a second shade.
- The Dynamic Island keeps showing the time while music plays: beside the cover when collapsed, and as a small label when expanded.
- The version in Settings › About is quiet grey text instead of a blue badge.
- Settings is easier to use: a search box finds any option, every page starts with a one-line summary, the most-used options come first, non-obvious options explain themselves, and each page has "Reset this page to defaults" (asks before resetting; pins, icons and weather coordinates stay).
- Every slider marks its default with a small tick and shows a ↺ button to go back to it once you change it.
- Dark mode for the Settings window: Settings › System › Appearance offers Light, Dark or Match Windows (the default, which follows the Windows app theme and switches live).

### Añadido
- Un brillo breve y suave alrededor de la Dynamic Island cuando llega una notificación (activado por defecto).
- La campana de notificaciones del dock brilla un momento cuando llega una notificación (activado por defecto); nunca con No molestar, Concentración o apps a pantalla completa.
- Los avisos muestran el logo de la app que los envía.
- Configuración rápida tiene siempre un mosaico de Wi-Fi y un panel de Bluetooth con Conectar / Desconectar para dispositivos de audio.

### Cambiado
- Se muestran las notificaciones de todas las apps.

## [0.2.7]

- One switch, Settings → Dock → "App opening & closing animation", now turns
  all of Docklume's window animations on or off. On: a window opened from the
  dock flies out of its icon, restoring from the dock flies it back out,
  minimizing or closing draws it into the icon (genie), and opening apps
  bounce. Off: Docklume adds no animation and Windows animates as usual. In
  0.2.6 the genie switch was only in Settings → Windows and "Animate opening
  apps" turned off only the bounce.
  Un solo interruptor, Configuración → Dock → "Animación al abrir y cerrar
  apps", activa o desactiva todas las animaciones de ventanas de Docklume.
  Activado: una ventana abierta desde el dock sale de su icono, restaurarla
  desde el dock la hace salir de nuevo, minimizarla o cerrarla la recoge en el
  icono (efecto genio) y las apps que se abren rebotan. Desactivado: Docklume
  no añade animaciones y Windows anima como siempre.

## [0.2.6]

- App closing animation: a window that closes is now drawn down into its dock
  icon with the genie effect too, as minimizing does, and minimize and restore
  are a little quicker (0.42 s). The genie switch in Settings → Dock is now
  called "App closing animation" and turns all of it on or off. A closing
  window flies from the last picture the dock took of it while it was in
  front, so very recent changes inside it may not show.
  Animación al cerrar apps: una ventana que se cierra ahora también se recoge
  hacia su icono del dock con el efecto genio, como al minimizar, y minimizar y
  restaurar son algo más rápidos (0,42 s). El interruptor del efecto genio en
  Configuración → Dock se llama ahora "Animación al cerrar apps" y lo activa o
  desactiva todo.
- A notification bell in the dock's tray, next to the volume. A click opens
  Docklume's notification list in the style of the Quick Settings panel: your
  recent Windows notifications grouped by app, newest first, with the app's
  icon, title, text and time. Click a notification to open its app, its × to
  dismiss it, or "Clear all". A red dot on the bell marks notifications you
  have not seen. Settings → Dock → System tray → "Notifications" hides it.
  Una campana de notificaciones en la bandeja del dock, junto al volumen. Un
  clic abre la lista de notificaciones de Docklume con el estilo del panel de
  configuración rápida: las notificaciones recientes de Windows agrupadas por
  app, de la más nueva a la más antigua, con el icono, el título, el texto y la
  hora. Un clic en una notificación abre su app, su × la descarta, y "Borrar
  todo" las quita todas. Un punto rojo en la campana marca las no vistas.
- New notifications also show on the Dynamic Island as a short banner with the
  app's icon, title and text, then fold away. Clicking the banner opens the
  app. The island and the list share the same notifications: one dismissed in
  either place is gone from both. Settings → Dynamic Island → Notifications:
  "Show on the Dynamic Island", "Show message contents", "Pause during Focus"
  (no banners while Focus or Do not disturb is on) and the display time.
  Las notificaciones nuevas también aparecen en la Dynamic Island como un aviso
  breve con el icono de la app, el título y el texto, y luego se pliegan. Un
  clic en el aviso abre la app. La isla y la lista comparten las mismas
  notificaciones: la que se descarta en un sitio desaparece de los dos.
- The open-app indicator shows on every theme and style: applying a gallery
  theme no longer turns it off, its colour picks black or white against the
  dock's own colour, faint theme colours are made readable, and a see-through
  dock gives it a thin halo so it shows over any wallpaper. The Side Dock's own
  style gets the indicator shape and colour controls too.
  El indicador de app abierta se ve con todos los temas y estilos: aplicar un
  tema de la galería ya no lo desactiva, su color elige negro o blanco según el
  color del dock, los colores tenues de los temas se hacen legibles y, con un
  dock transparente, lleva un halo fino para verse sobre cualquier fondo. El
  estilo propio del dock lateral también tiene la forma y el color del
  indicador.

## [0.2.5]

- Clicking an app with two or more open windows now shows them side by side
  in a preview popup; click a card to switch to that window or its × to close
  it. Apps with one window still switch straight to it. Settings → Dock →
  "Click shows all windows" turns this off. Many windows wrap into rows.
  Al hacer clic en una app con dos o más ventanas abiertas se muestran una
  junto a otra en una ventana de vistas previas; un clic en una tarjeta cambia
  a esa ventana y su × la cierra. Las apps con una sola ventana siguen
  cambiando directamente a ella. Ajustes → Dock → "Clic muestra todas las
  ventanas" lo desactiva. Muchas ventanas se reparten en filas.
- Settings → Side Dock → "Follow main dock theme" (on by default). Off, the
  Side Dock gets its own theme from the gallery or its own colour, opacity,
  blur, corners, border, icon size and spacing.
  Ajustes → Dock lateral → "Seguir el tema del dock principal" (activado de
  forma predeterminada). Desactivado, el dock lateral usa su propio tema de la
  galería o su propio color, opacidad, desenfoque, esquinas, borde, tamaño de
  iconos y espaciado.
- New Docklume logo for the app, the installer, the Settings app, the island
  and the Microsoft Store package.
  Nuevo logotipo de Docklume para la app, el instalador, Ajustes, la isla y el
  paquete de Microsoft Store.

## [0.2.4]

- Settings → Dock → "Show the Start button" hides the Windows button at the
  beginning of the dock. It stays on by default.
  Ajustes → Dock → "Mostrar el botón Inicio" oculta el botón de Windows al
  principio del dock. Sigue activado de forma predeterminada.
- New Quick Settings item in the system tray: Wi-Fi, Bluetooth, airplane
  mode, Focus, night light and battery saver tiles, brightness and volume
  sliders, battery level and a link to all of Windows Settings. Controls
  Windows does not let apps change open their page in Settings. The
  brightness slider appears only on screens that support it.
  Nuevo elemento Configuración rápida en la bandeja: Wi-Fi, Bluetooth, modo
  avión, Concentración, luz nocturna y ahorro de batería, controles de brillo
  y volumen, nivel de batería y un acceso a la Configuración de Windows. Lo
  que Windows no deja cambiar abre su página en Configuración. El brillo solo
  aparece en pantallas que lo admiten.
- New tray icons drawn for Docklume: an Ethernet icon on a wired connection,
  Wi-Fi bars on a wireless one, an offline icon, and a speaker that shows
  muted, low, medium and high volume.
  Nuevos iconos de bandeja propios: Ethernet con cable, barras de Wi-Fi sin
  cable, sin conexión, y un altavoz que muestra silencio y volumen bajo, medio
  y alto.
- The menu of an app in the dock now lists recent files when the app shares
  them, opens a new window from the app's name, and has "Pin to Dock",
  "Close window" / "Close all windows" and "End task", which ends the app's
  process and its child processes.
  El menú de una app del dock muestra los archivos recientes cuando la app los
  comparte, abre otra ventana desde el nombre de la app, y tiene "Anclar al
  Dock", "Cerrar ventana" / "Cerrar todas las ventanas" y "Finalizar tarea",
  que termina el proceso de la app y sus procesos hijos.
- Window previews: resting the pointer on an open app shows live previews of
  its windows. Click one to switch to it, or its × to close it. Settings →
  Dock → "Window previews on hover" turns them off.
  Vistas previas de ventanas: al dejar el puntero sobre una app abierta se ven
  sus ventanas en vivo. Un clic cambia a la ventana y la × la cierra. Se
  desactivan en Ajustes → Dock.
- Dynamic Island: weather beside the clock in the collapsed island, a
  Hardware Monitor page (CPU, memory, GPU, network, disk) and a wide
  Performance pill (FPS, CPU, RAM, GPU, disk), each with its own switch. The
  page dots can be clicked to change page.
  Isla dinámica: el tiempo junto al reloj en la isla contraída, una página de
  hardware (CPU, memoria, GPU, red, disco) y una píldora de rendimiento (FPS,
  CPU, RAM, GPU, disco), cada una con su interruptor. Los puntos de página se
  pueden pulsar para cambiar de página.

## [0.2.3]

- On Windows builds that let the taskbar sit on any screen edge (for example
  at the top), asking Windows to auto-hide it has no effect: the invisible
  taskbar keeps reserving its band, Explorer takes that space back whenever
  it is released, and maximized windows stop short of the screen edge with
  bare wallpaper above them. The bar behind the dock now also covers that
  band, so no wallpaper shows there.
  En las versiones de Windows donde la barra de tareas puede estar en
  cualquier borde (por ejemplo arriba), pedirle que se oculte no funciona: la
  barra invisible sigue reservando su franja y las ventanas maximizadas no
  llegan al borde, dejando ver el fondo. La barra detrás del dock ahora
  también cubre esa franja.
- The strip the dock reserves along the screen edge is now filled by a bar of
  the dock's colour across the whole width, so the wallpaper no longer shows
  on both sides of the dock and maximized windows meet a bar that ends flush
  with the screen edge. The bar is nearly opaque and covers the whole band
  between the windows and the screen edge, even when another bar or the
  taskbar still holds space there, and follows the work area when it changes.
  Settings → Dock → "Bar behind the dock" turns it off.
  La franja que el dock reserva en el borde de la pantalla ahora se rellena
  con una barra del color del dock a todo el ancho, para que no se vea el
  fondo de escritorio a los lados. Se puede desactivar en Ajustes → Dock.
- The network and sound items of the System tray now open panels drawn by the
  dock itself (frosted glass, rounded corners, soft shadow, pill switches and a
  rounded slider, light or dark with the system, 180 ms scale-and-fade from the
  icon): Wi-Fi switch and the list of networks, Ethernet status, Bluetooth and
  Airplane switches; output volume with a mute button and the list of output
  devices (a check on the current one). Esc, a click outside or a second click
  on the icon close them. A secured network the PC has no profile for opens
  Windows' own connect window, so no password is typed in the dock.
  Los elementos de red y sonido de la bandeja ahora abren paneles dibujados por
  el propio dock (vidrio esmerilado, esquinas redondeadas, interruptores y
  control deslizante) en lugar de los paneles de Windows. Los iconos ocultos
  siguen usando el panel propio de Windows, porque Windows no permite listar
  esos iconos ni reenviarles los clics.
- New System tray at the end of the dock, after a divider, now that the Windows
  taskbar is hidden: a "^" button that opens the notification area's hidden
  icons (Windows' own flyout, so their clicks and menus work), the network
  (shows the connection; click for the network panel) and the volume (shows
  mute and level; click for the sound panel, scroll to change it). Each item
  has its own switch in Settings → Dock → System tray, all on by default.
  The panels these open (hidden icons, quick settings, sound output) get a
  small close button at their top right corner, in the dock's look; Esc and a
  click outside close them too. The hidden-icons flyout opens by the "^"
  button with a short fade and slide, clicking "^" again closes it without
  touching its icons, and it stays in place while it is open.
- New Side Dock: an optional second dock on the left or right edge for more
  apps (Settings → Dock → Side Dock, off by default). It has its own apps (use
  Move to Side Dock / Move to Main Dock in Settings or in an app's dock menu),
  uses the main dock's size, spacing and theme, shows only on the desktop and
  fades away while you work in an app. It never takes screen space from your
  windows.
- New Dynamic Island switch (Settings → Dynamic Island, on by default). Off,
  the island and the notification island stop right away; on, they start again
  with no restart.
- New App Icons section in Settings lists every app in the dock with its
  current icon. Change… sets a custom icon from a PNG or ICNS (.icns) file;
  Reset to default restores the app's own icon. Custom icons are copied to
  %APPDATA%/Docklume/icons and show in the dock right away.
- Dock height, space between icons and gap from the screen edge are new
  sliders in Settings → Dock. Icon size now goes from 24 to 128 px. All of
  them apply live.
- Sharper icons: the dock loads each icon at a larger source size and scales
  it down with a high-quality filter for the current size and display scale.
  ICNS files use their best-matching image.
- Fixed the gap between the dock and the bottom of the screen. The dock could
  reserve its space on top of the taskbar's while the taskbar was still being
  hidden at startup, so maximized windows stopped well above the dock. The dock
  now waits for the edge to be free, re-checks when the work area changes, and
  sits flush with the edge by default (the old fixed 8 px margin is now the
  Gap from screen edge setting, default 0).
- Maximized windows now end exactly at the top of the dock at every display
  scale. The reserved space used to include the edge gap twice, leaving a band
  of desktop above the dock.
- New Themes section with built-in dock themes and a Custom style editor:
  tint color, transparency, blur, roundness, shadow, border (glass, solid or
  none, with color and width), top highlight and running indicator (dot, bar
  or line, with its own color).
- Optional click-through for the empty areas of the dock.
- Custom app icons and Reset to default now show in the dock right away.
- Refreshed About section: logo, version, developer, contact
  (mail@sadiqtbh.com) and website.
- New Docklume app icon and logo everywhere: the app and launcher icon (every
  Windows size from 16 to 256 px), Settings, the tray, About and the MSIX
  package logos at every display scale.
- Existing 0.2.2 settings carry over and new options start at their defaults.
  The dock now sits flush with the screen edge; set Gap from screen edge to
  8 px for the previous floating look.

## [0.1.7]

### English

- Faster startup: Docklume now uses a Windows sign-in task instead of the Run
  key, and keeps the taskbar hidden when Windows shuts down or restarts.
- Taskbar pins stay in sync with the dock, including changes made while Docklume
  is closed. Imported pins keep their order and include Store apps; removed
  apps no longer remain as broken dock icons.
- The dock menu can import apps pinned to the Windows taskbar. Unchecking
  "Keep in Dock" also unpins the app from the taskbar.
- Middle-click or Shift-click opens another app window; Ctrl+Shift-click or
  the dock menu opens an app as administrator. The menu bar's right edge and
  the dock menu can show the desktop.
- The menu bar shows the active input language and privacy indicators for
  microphone, camera, and location use. Its clock follows time and time-zone
  changes, and switching virtual desktops updates the dock immediately.
- Genie: maximized and snapped windows now fly using the area they occupy on
  screen, without jumping to a different size.

### Español

- Inicio más rápido: Docklume ahora usa una tarea de Windows al iniciar sesión
  en lugar de la clave Run y mantiene oculta la barra de tareas al apagar o
  reiniciar Windows.
- Las apps fijadas en la barra de tareas se sincronizan con el dock, incluso
  si el cambio ocurre mientras Docklume está cerrado. Las apps importadas
  conservan su orden e incluyen las de la Store; las desinstaladas ya no quedan
  como iconos rotos.
- El menú del dock permite importar las apps fijadas en la barra de tareas.
  Desmarcar «Mantener en el Dock» también desancla la app de la barra.
- El clic central o Mayús+clic abre otra ventana; Ctrl+Mayús+clic o el menú del
  dock abre una app como administrador. El borde derecho de la barra superior
  y el menú del dock permiten mostrar el escritorio.
- La barra superior muestra el idioma de entrada activo e indicadores cuando
  se usan el micrófono, la cámara o la ubicación. El reloj sigue los cambios
  de hora y zona horaria, y al cambiar de escritorio virtual el dock se
  actualiza de inmediato.
- Genio: las ventanas maximizadas o acopladas vuelan usando el área que ocupan
  en pantalla, sin saltar a otro tamaño.

## [0.1.6]

### English

- Windows 10 support (version 1903 or later). The dock used to close right
  after starting there. On Windows 10 the dock and menu bar are solid instead
  of glass, since it has no backdrop blur for desktop apps.
- The menu bar's "^" button opens Windows' hidden notification-area icons.
- A curved menu bar island shows usage for supported AI coding
  assistants while they are running. It can
  be turned off in Settings → Menu bar.
- Settings has a clearer layout with separate Dock, Windows, Menu bar and
  System sections, and its window can be resized or maximized.
- Minimized windows now fly into their app's dock icon by default. Live
  thumbnails on the right side of the dock remain available as an option.
- The active-app click option was removed: clicking the app in front minimizes
  it, as on the Windows taskbar.
- The dock's Docklume icon is sharper, and the Start button uses the Windows
  logo.
- Settings can turn off automatic update checks. The website adds privacy and
  code-signing policy pages.

### Español

- Soporte para Windows 10 (versión 1903 o posterior). Antes el dock se cerraba
  nada más arrancar ahí. En Windows 10 el dock y la barra superior son sólidos
  en lugar de cristal, porque no ofrece desenfoque de fondo a las apps de
  escritorio.
- El botón «^» de la barra superior abre los iconos ocultos del área de
  notificación de Windows.
- Una isla curva en la barra superior muestra el uso de los asistentes de
  programación con IA compatibles mientras están abiertos.
  Se puede desactivar en Ajustes → Barra superior.
- Ajustes tiene secciones separadas para Dock, Ventanas, Barra superior y
  Sistema; su ventana se puede redimensionar o maximizar.
- Por defecto, las ventanas minimizadas vuelan hacia el icono de su app en el
  dock. Las miniaturas en vivo a la derecha siguen disponibles como opción.
- Se quitó la opción de clic en la app activa: al hacer clic en la app que está
  delante, se minimiza, como en la barra de Windows.
- El icono de Docklume se ve más nítido en el dock y el botón Inicio usa el logo
  de Windows.
- Ajustes permite desactivar la búsqueda automática de actualizaciones. La web
  incorpora páginas de privacidad y firma de código.

## [0.1.5]

### English

- The dock appears sooner at startup (about 170 ms instead of 260-450 ms).
- Lower idle CPU: windows changing their title (terminals, browsers) no longer
  make the dock re-read every window.
- Genie starts sooner after minimizing: the screen copy no longer waits extra
  frames.
- Fixed: the dock and menu bar could stay black after energy saver; without
  transparency they are now solid gray, as macOS draws them with "Reduce
  transparency".
- Fixed: the menu bar could miss an update and showed no app name until the
  first window switch.
- Menu bar: the battery shows a charging bolt.
- Settings: options that depend on another fold away under it.

### Español

- El dock aparece antes al arrancar (unos 170 ms en lugar de 260-450 ms).
- Menos CPU en reposo: las ventanas que cambian de título (terminales,
  navegadores) ya no hacen que el dock relea todas las ventanas.
- El genio empieza antes al minimizar: la copia de pantalla ya no espera
  fotogramas de más.
- Corregido: el dock y la barra superior podían quedarse negros tras el ahorro
  de energía; sin transparencia ahora son grises sólidos, como macOS con
  «Reducir transparencia».
- Corregido: la barra superior podía perder una actualización y no mostraba el
  nombre de la app hasta el primer cambio de ventana.
- Barra superior: la batería muestra un rayo mientras carga.
- Ajustes: las opciones que dependen de otra se pliegan bajo ella.

## [0.1.4]

### English

- Maintenance release: align Genie default documentation and tests with the
  shipped setting.
- Website: add an Open Graph preview image and document the observed idle
  memory reading.

### Español

- Versión de mantenimiento: alinear la documentación y las pruebas del efecto
  Genio con el ajuste publicado.
- Web: añadir una imagen de vista previa Open Graph y documentar la lectura
  observada de memoria en reposo.

## [0.1.2]

### English

- Updates are announced in Settings: a banner above every section with
  "Update now", "Later" and "What's new", download progress, and a badge on
  System while an update waits.
- Smoother Genie effect: the system compositor now runs the whole animation
  at the display's refresh rate, and it no longer skips its first frames.
- Genie: no more flash when minimizing, and a window restored with Alt+Tab or
  from the app itself animates again the next time it is minimized.
- Fixed: the Dock section of Settings could not scroll to its last options.
- Fixed: opening Settings twice opened two windows; it now brings the open one
  to the front.
- Fixed: with an app running as administrator in front (Task Manager, an admin
  terminal, an installer), the dock's Start button and the menu bar buttons did
  nothing, because Windows drops simulated keys aimed at such apps.

### Español

- Las actualizaciones se anuncian en Ajustes: un aviso encima de cada sección
  con «Actualizar ahora», «Más tarde» y «Novedades», progreso de la descarga y
  una insignia en Sistema mientras haya una pendiente.
- Efecto genio más fluido: el compositor del sistema ejecuta toda la animación
  a la frecuencia del monitor y ya no se salta sus primeros fotogramas.
- Genio: ya no hay destello al minimizar, y una ventana restaurada con Alt+Tab o
  desde la propia app vuelve a animarse la siguiente vez que se minimiza.
- Corregido: la sección Dock de Ajustes no dejaba bajar hasta las últimas opciones.
- Corregido: abrir Ajustes dos veces abría dos ventanas; ahora trae al frente la abierta.
- Corregido: con una app de administrador delante (Administrador de tareas, una
  terminal de administrador, un instalador), el botón Inicio del dock y los botones
  de la barra superior no hacían nada, porque Windows descarta las teclas simuladas
  dirigidas a esas apps.

## [0.1.1]

### English

- Menu bar: network (Wi-Fi strength, Ethernet or offline) and volume, updated
  as they change. Search, Task View and Widgets buttons appear when they are on
  in your Windows taskbar settings.
- Clicking the app that is already in front minimizes it, as the Windows
  taskbar does; click again to bring it back. Settings can switch this to
  "do nothing", as on a Mac.
- Apps opened from the dock come to the front reliably instead of sometimes
  opening behind other windows.
- Minimized apps that run as administrator, such as Task Manager, can be brought
  back from the dock.
- Settings: restore defaults, and options to show open-app indicators, show
  recent apps and animate opening apps.

### Español

- Barra superior: red (intensidad del Wi-Fi, Ethernet o sin conexión) y volumen,
  actualizados al momento. Los botones de búsqueda, Vista de tareas y Widgets
  aparecen si los tienes activados en la barra de tareas de Windows.
- Clic en la app que ya está delante la minimiza, como la barra de Windows; otro
  clic la vuelve a traer. En Ajustes se puede cambiar a «no hacer nada», como en Mac.
- Las apps abiertas desde el dock aparecen delante siempre, en vez de abrirse a
  veces detrás de otras ventanas.
- Las apps minimizadas que se ejecutan como administrador, como el Administrador
  de tareas, se pueden recuperar desde el dock.
- Ajustes: restablecer valores y opciones para mostrar los indicadores de apps
  abiertas, mostrar las apps recientes y animar al abrir apps.

## [0.1.0]

### English

- First release: glass dock with magnification, live minimized-window
  thumbnails, optional Genie effect, menu bar, Settings app in English and
  Spanish, one-step installer and in-app updates.

### Español

- Primera versión: dock de cristal con ampliación, miniaturas en vivo de las
  ventanas minimizadas, efecto genio opcional, barra superior, app de Ajustes en
  español e inglés, instalador de un paso y actualizaciones desde la app.

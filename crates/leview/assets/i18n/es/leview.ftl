window-minimise = Minimizar
window-maximise = Maximizar
window-restore = Restaurar
window-close = Cerrar

shortcut-open = Ctrl+O

start-title = Suelta un archivo aquí
start-subtitle = Una imagen, un video o una canción
start-open = Abrir…
start-drop-title = Suelta para abrir
start-drop-count = { $count ->
    [one] { $count } archivo
   *[other] { $count } archivos
}

error-unsupported-title = Leview no puede abrir este formato
error-unsupported-text = No es una imagen, un video ni una canción que Leview admita.
error-damaged-title = Este archivo está dañado
error-damaged-text = Su contenido está incompleto o fue alterado, así que no se puede mostrar.
error-not-found-title = Este archivo ya no está aquí
error-not-found-text = Se movió, se renombró o se eliminó, o se desconectó su unidad.
error-no-permission-title = No tienes permiso para abrir este archivo
error-no-permission-text = Pide acceso a su propietario o al administrador de este equipo.
error-too-large-title = Este archivo es demasiado grande para Leview
error-too-large-text = Leview abre imágenes de hasta 1 GB, 268 megapíxeles y 65.535 píxeles por lado.
# Para lo que no es culpa del archivo. No está en el diseño.
error-failed-title = Leview no pudo abrir este archivo
error-failed-text = Es posible que otro programa lo esté usando o que falte memoria en el equipo. Inténtalo de nuevo en un momento.

file-loading = Abriendo…

notice-dismiss = Descartar

player-position = Posición
player-play = Reproducir
player-pause = Pausa
player-play-again = Reproducir de nuevo
player-elapsed = Tiempo transcurrido
player-remaining = Tiempo restante. Haz clic para ver el total
player-total = Tiempo total. Haz clic para ver el restante
player-mute = Silenciar
player-unmute = Activar el sonido
player-volume = Volumen
player-full-screen = Pantalla completa
player-exit-full-screen = Salir de pantalla completa
player-sound-unsupported = El sonido de este video no es compatible. Solo se verá la imagen.
player-damaged = El video está dañado a partir de { $time } y no puede continuar.
player-speed = Velocidad
player-speed-value = { $value }x
player-subtitles-failed = No se puede abrir ese archivo de subtítulos. Leview lee { $formats }.
player-left-at = Dejaste este video en { $time }
player-continue = Continuar desde { $time }
# Es solo para los lectores de pantalla, y no está en el diseño.
player-preview = Imagen de este momento

frame-save = Guardar fotograma como imagen
frame-save-as = Guardar fotograma como…
frame-title = Guardar fotograma
frame-accept = Guardar
frame-saved = Fotograma guardado como { $name }
tracks-title = Audio y subtítulos
tracks-audio = Audio
tracks-subtitles = Subtítulos
tracks-none = Ninguno
tracks-unnamed = Pista { $number }
tracks-from-file = { $name } (de un archivo)
tracks-load = Cargar desde un archivo…
tracks-delay = Retraso
tracks-delay-value = { $value } s
tracks-earlier = Subtítulos antes
tracks-later = Subtítulos después

shortcut-play = Espacio
shortcut-mute = M
shortcut-full-screen = F11
shortcut-exit-full-screen = Esc
shortcut-cancel = Esc
shortcut-accept = Intro
shortcut-left = Izquierda
shortcut-right = Derecha
shortcut-page-up = Re Pág
shortcut-page-down = Av Pág
shortcut-zoom-in = +
shortcut-zoom-out = -

media-previous = Anterior
media-next = Siguiente

music-no-cover = Sin portada
music-cover = Portada de { $name }
music-shuffle = Aleatorio
music-repeat-off = Repetición desactivada
music-repeat-all = Repetir todo
music-repeat-one = Repetir esta canción
music-skipped = { $name } no se puede reproducir, así que se omitió
music-skipped-many = { $count } canciones no se pueden reproducir, así que se omitieron
music-damaged = { $name } está dañada a partir de { $time }, así que se omitió el resto
music-damaged-last = { $name } está dañada a partir de { $time } y no puede continuar
music-nothing-plays = Ninguna de estas canciones se puede reproducir

queue-title = Cola
queue-close = Cerrar panel
queue-failed = No se puede reproducir
queue-current = En reproducción

open-many-title = ¿Abrir { $count } ventanas?
open-many-text = Elegiste { $count } imágenes y videos, y cada uno se abre en su propia ventana.
open-many-songs = { $count ->
    [one] La canción se abre en una ventana más.
   *[other] Las { $count } canciones se abren juntas en una ventana más.
}
open-many-accept = Abrir { $count } ventanas

dialog-cancel = Cancelar

# Lo que se hace con un archivo.
file-copy = Copiar
file-delete = Eliminar
file-show = Mostrar en la carpeta
picture-copied = Imagen copiada
file-copied = Archivo copiado
delete-title = ¿Eliminar { $name }?
delete-text = Irá a la Papelera de reciclaje.
delete-accept = Eliminar
delete-forever-title = ¿Eliminar { $name } de forma permanente?
delete-forever-text = No puede ir a la Papelera de reciclaje, así que no podrás recuperarlo.
delete-forever-accept = Eliminar de forma permanente
file-in-bin = { $name } está en la Papelera de reciclaje
file-deleted = { $name } se eliminó de forma permanente
# A cada una le sigue un motivo.
copy-failed = No se pudo copiar { $name }.
delete-failed = No se pudo eliminar { $name }.
show-failed = No se pudo mostrar { $name } en su carpeta.
frame-failed = No se pudo guardar el fotograma de { $name }.
reason-in-use = Otro programa lo está usando.
reason-no-permission = No tienes permiso.
reason-not-found = Ya no está aquí.
reason-too-large = Falta memoria en el equipo.
reason-damaged = Está dañado o cambió después de abrirlo.
reason-disk-full = Falta espacio en la unidad.
reason-clipboard = Otro programa está usando el portapapeles. Inténtalo de nuevo en un momento.
reason-unknown = Windows no pudo hacerlo. Inténtalo de nuevo en un momento.

image-fit = Ajustar
image-fit-name = Ajustar a la ventana
image-actual-size = Tamaño real
image-zoom-out = Alejar
image-zoom-in = Acercar
image-zoom = Zoom
image-percentage = { $percent } %

menu-more = Más
menu-open = Abrir…
menu-print = Imprimir…
menu-settings = Configuración

settings-title = Configuración
settings-theme = Tema
theme-light = Claro
theme-dark = Oscuro
theme-system = Sistema
settings-accent = Color de énfasis
accent-teal = Verde azulado
accent-blue = Azul
accent-violet = Violeta
accent-magenta = Magenta
accent-red = Rojo
accent-orange = Naranja
accent-olive = Oliva
accent-green = Verde
accent-graphite = Grafito
accent-custom = Color personalizado
accent-windows = Usar el color de énfasis de Windows
colour-shade = Saturación y brillo
colour-shade-value = Saturación { $saturation } %, brillo { $brightness } %
colour-hue = Tono
colour-code = Código de color
settings-language = Idioma
language-system = Sistema
# Each language has its own name in both files.
language-spanish = Español
language-english = English
settings-history = Historial de videos
history-remember = Recordar dónde dejé los videos largos
history-explanation = Videos de 10 minutos o más. Se guarda solo en este equipo.
history-clear = Borrar historial
history-cleared = Historial borrado
history-not-cleared = No se pudo borrar el historial. Inténtalo de nuevo en un momento.
settings-about = Acerca de
about-maker = Hecho por Servaltek
about-licences = Licencias de terceros
licences-back = Volver a la configuración
licences-intro = Leview incluye trabajo de otras personas. Selecciona un componente para leer su licencia.

# Lo que Windows dice de Leview en su Configuración y en «Abrir con».
application-description = Aplicación gratuita que abre imágenes, videos y música, hecha por Servaltek

settings-default = Aplicación predeterminada
family-images = Imágenes
family-videos = Videos
family-music = Música
default-count = { $ours } de { $all } se abren con Leview
default-format-ours = { $format }: se abre con Leview
default-format-other = { $format }: se abre con otra aplicación
default-everything = Leview abre todos los formatos que admite.
default-open = Abrir Configuración de Windows
# «Establecer predeterminado» es el botón que muestra Windows al elegir una aplicación para un tipo de archivo.
# Solo para los navegadores tiene uno que sirve para todos sus tipos.
default-how = En la página que se abre, elige un tipo de archivo, como .jpg, después Leview y «Establecer predeterminado». Windows solo permite elegirlo allí, un tipo cada vez.
default-how-general = En la página que se abre, busca Leview y selecciónalo. Después elige un tipo de archivo, como .jpg, luego Leview y «Establecer predeterminado». Windows solo permite elegirlo allí, un tipo cada vez.

offer-title = ¿Abrir tus archivos con Leview?
offer-text = Las imágenes, los videos y la música se abrirían en Leview con doble clic. Windows necesita que lo confirmes:
offer-step-own = Se abrirá la Configuración de Windows en la página de Leview.
offer-step-general = Se abrirá la Configuración de Windows en la lista de aplicaciones.
offer-step-search = Busca Leview y selecciónalo.
offer-step-type = Elige un tipo de archivo, como .jpg, después Leview y «Establecer predeterminado».
offer-step-back = Haz lo mismo con los demás tipos que quieras y vuelve aquí.
offer-drawing = En la Configuración de Windows, el botón que hay que elegir después de seleccionar Leview para un tipo de archivo
offer-drawing-general = En la Configuración de Windows, el cuadro para buscar Leview y el botón que hay que elegir después de seleccionarlo para un tipo de archivo
offer-set-default = Establecer predeterminado
offer-once = Esta sugerencia no volverá a aparecer. Puedes hacerlo más tarde desde Configuración.
offer-not-now = Ahora no
offer-done-title = Leview ya abre tus archivos
offer-some-title = Leview abre algunos de tus archivos
offer-none-title = Leview aún no es la aplicación predeterminada
offer-ours = Se abren con Leview
offer-other = Otra aplicación
offer-later = Puedes cambiarlo cuando quieras desde Configuración.
offer-done = Listo
offer-again = Intentar de nuevo
offer-close = Cerrar

# The information panel.
info-title = Información
info-close = Cerrar panel
info-name = Nombre
info-folder = Carpeta
info-size = Tamaño en disco
info-dimensions = Dimensiones
info-pages = Páginas
info-format = Formato
info-colour-depth = Prof. de color
info-created = Creación
info-modified = Modificación
info-photo = Foto
info-taken = Fecha de toma
info-camera = Cámara
info-lens = Lente
info-aperture = Apertura
info-exposure = Exposición
info-iso = ISO
info-focal-length = Distancia focal
info-coordinates = Coordenadas
info-map = Ver en un mapa
info-duration = Duración
info-container = Contenedor
info-resolution = Resolución
info-frame-rate = Fotogramas
info-video-codec = Códec de video
info-total-bit-rate = Tasa de bits total
info-recording = Grabación
info-recording-date = Fecha
info-device = Dispositivo
info-location = Ubicación
info-audio = Audio
info-subtitles = Subtítulos
info-codec = Códec
info-channels = Canales
info-sample-rate = Muestreo
info-bit-rate = Tasa de bits
info-song = Canción
info-song-title = Título
info-artist = Artista
info-album = Álbum
info-album-artist = Artista del álbum
info-track = Pista
info-year = Año
info-genre = Género
info-all = Todos los metadatos
info-copy = Copiar
info-selection = Selección
info-pixels = { $width } × { $height } px
info-pages-count = { $count } (se muestra la primera)
info-bits = { $count ->
    [one] { $count } bit
   *[other] { $count } bits
}
info-frames = { $count } fps
info-mono = Mono
info-stereo = Estéreo
info-channel-count = { $count ->
    [one] { $count } canal
   *[other] { $count } canales
}
info-track-name = { $number } · { $language }
info-no-language = Sin idioma
# What a screen reader says of each detail.
info-detail = { $name }: { $value }

shortcut-info = I
shortcut-copy = Ctrl+C
shortcut-delete = Supr

# Guardar una imagen.
file-save-as = Guardar como
save-title = Guardar imagen
save-name = Nombre
save-folder = Carpeta
save-change-folder = Cambiar…
save-format = Formato
save-quality = Calidad
save-smaller = Archivo más liviano
save-better = Mejor calidad
save-size = Unos { $size }
save-size-pending = Calculando el tamaño…
save-size-unknown = No se conoce el tamaño
save-width = Ancho
save-height = Alto
save-pixels = px
save-locked = Proporción bloqueada
save-unlocked = Proporción desbloqueada
save-original-size = Original: { $width } × { $height } px
save-edited-size = Con tus cambios: { $width } × { $height } px
save-replace = Reemplazar original…
save-copy = Guardar como copia
save-saving = Guardando…
save-preparing = Preparando la imagen…
# Lo que va entre paréntesis después del nombre del original.
save-mark-edited = editada
save-mark-copy = copia
save-name-letters = Un nombre de archivo no puede contener \ / : * ? " < > |
save-name-empty = Escribe un nombre.
save-name-device = Windows se reserva este nombre. Elige otro.
save-name-long = Este nombre es demasiado largo.
save-name-original = Este es el nombre del original. Elige otro.
save-folder-wrong = Escribe la ruta completa de una carpeta, como C:\Imágenes.
save-sides-wrong = Cada lado puede tener de 1 a { $side } px, y toda la imagen hasta { $megapixels } megapíxeles.
save-notices = Avisos
save-white = { $format } no tiene transparencia. Las partes transparentes quedarán blancas.
save-one-frame = Solo se guardará el fotograma que se ve, sin la animación.
save-one-page = Solo se guardará la página que se ve, sin las demás.
save-fewer-bits = El original tiene { $bits } bits por canal. Lo que se guarde tendrá 8.
save-stretched = La imagen se va a deformar: el ancho y el alto ya no guardan la proporción del original.
# La foto de un celular puede tener esto además de su imagen.
save-without-video = Esta foto tiene un video corto. Lo que se guarde tendrá solo la imagen.
save-without-hdr = Esta foto tiene datos HDR, que la hacen brillar más en algunas pantallas. Lo que se guarde no los tendrá.
save-without-depth = Esta foto tiene un mapa de profundidad, que algunos programas usan para desenfocar el fondo. Lo que se guarde no lo tendrá.
save-no-metadata = { $format } no guarda metadatos, como la fecha, la cámara o el lugar.
save-less-metadata = Algunos metadatos del original no se guardarán.
save-no-replace-format = No se puede reemplazar el original: Leview abre archivos { $format }, pero no puede escribirlos.
save-no-replace-pages = No se puede reemplazar el original porque se perderían sus otras páginas.
save-no-replace-animation = No se puede reemplazar el original porque se perdería su animación.
save-no-replace-layers = No se puede reemplazar el original porque se perderían sus capas.
save-no-replace-channels = No se puede reemplazar el original porque tiene canales que no se ven, y se perderían.
save-no-replace-pictures = No se puede reemplazar el original porque tiene otras imágenes que no se ven, y se perderían.
save-no-replace-other = Para reemplazar el original, elige { $format }, que es su formato.
save-exists-title = Ese nombre ya está en uso
save-exists-text = Ya hay un archivo llamado { $name } en esta carpeta. ¿Quieres sobrescribirlo?
save-exists-other = Elegir otro nombre
save-exists-accept = Sobrescribir
save-replace-title = ¿Reemplazar { $name }?
save-replace-edited = El original se sobrescribirá con tus cambios. Esto no se puede deshacer.
save-replace-text = El original se sobrescribirá. Esto no se puede deshacer.
save-replace-changed = El archivo cambió después de abrirlo, y esos cambios también se perderán.
save-replace-video = Su video corto también se perderá.
save-replace-hdr = Sus datos HDR, que la hacen brillar más en algunas pantallas, también se perderán.
save-replace-depth = Su mapa de profundidad, que algunos programas usan para desenfocar el fondo, también se perderá.
save-replace-accept = Reemplazar original
save-failed-title = La imagen no se guardó
save-failed-disk-full = La unidad { $drive } está llena. Libera espacio o elige otra carpeta.
save-failed-no-permission = No tienes permiso para escribir en esta carpeta. Elige otra.
save-failed-no-permission-original = No tienes permiso para cambiar { $name }. Guarda una copia.
save-failed-in-use = Otro programa está usando { $name }. Ciérralo allí e inténtalo de nuevo.
save-failed-not-found = Esta carpeta no está. Elige otra.
save-failed-memory = Falta memoria para esta imagen. Prueba con un tamaño menor.
save-failed-changed = La imagen cambió después de abrirla. Ábrela de nuevo para guardarla.
save-failed-unknown = Leview no pudo escribir el archivo. Inténtalo de nuevo en un momento.
save-failed-edits = Tus cambios siguen aquí y el original no cambió.
save-failed-original = El original no cambió.
save-failed-editing = Volver a editar
save-failed-close = Cerrar
save-failed-folder = Elegir otra carpeta
save-failed-again = Intentar de nuevo
# Windows falló a mitad de camino y no se pudo deshacer.
save-aside-text = Windows apartó { $name } y no pudo devolverlo a su lugar. El archivo que estaba ahora se llama { $old }, y la imagen nueva { $new }. Los dos están en la misma carpeta: cambia a { $name } el nombre del que quieras.
save-unsure-text = Windows falló mientras reemplazaba { $name }, y Leview no pudo comprobar cómo quedaron los archivos. Si el archivo que estaba no está en su lugar, está en la misma carpeta como { $old }. La imagen nueva está allí como { $new }.
save-closing-title = Todavía se está guardando
save-closing-text = Si cierras ahora, se cancela el guardado. El original no cambia en ningún caso.
save-closing-replace = Si cierras ahora, se cancela el guardado y el original queda como estaba.
save-closing-edits = Si cierras ahora, se cancela el guardado y se pierden tus cambios. El original no cambia en ningún caso.
save-closing-cancel = Cancelar y cerrar
save-closing-wait = Esperar
copy-saved = Copia guardada
copy-saved-leftover = Copia guardada. El archivo que reemplazó no se pudo eliminar y sigue en la carpeta como { $name }.
original-replaced = Se reemplazó { $name }
original-replaced-leftover = Se reemplazó { $name }. Su versión anterior no se pudo eliminar y sigue en la carpeta como { $old }.
saved-exposed = Se guardó { $name }, pero puede tener todavía una copia pequeña de lo que ocultaste, que no se pudo eliminar. Antes de compartirlo, guárdalo con otro nombre.
# Va después del anterior.
saved-exposed-leftover = El archivo que reemplazó no se pudo eliminar y sigue en la carpeta como { $name }.

shortcut-save = Ctrl+S
shortcut-save-frame = Ctrl+Mayús+S
shortcut-print = Ctrl+P

# Editor de una imagen
edit-name = Editar
edit-animated = Las imágenes animadas no se pueden editar
edit-failed = No se pudo editar { $name }.
print-failed = No se pudo imprimir { $name }.
edit-not-drawn = No se pudo mostrar el último cambio. Lo que ves no es lo que se guardaría.
edit-undo = Deshacer
edit-redo = Rehacer
edit-leave = Salir
edit-save = Guardar
edit-unsaved = Sin guardar
edit-tools = Herramientas
edit-crop = Recortar
edit-rotate = Girar
edit-adjust = Ajustes
edit-proportion = Proporción
edit-free = Libre
edit-original = Original
edit-1-1 = 1:1
edit-4-3 = 4:3
edit-3-2 = 3:2
edit-16-9 = 16:9
edit-size = Tamaño resultante
edit-size-value = { $width } × { $height } px
edit-reset = Restablecer
edit-apply = Aplicar recorte
edit-frame = Marco del recorte
edit-frame-help = Las flechas mueven el marco. Con Mayús, cambian su tamaño.
edit-turn = Girar 90°
edit-left = Izquierda
edit-right = Derecha
edit-flip = Voltear
edit-across = En horizontal
edit-down = En vertical
edit-straighten = Enderezar
edit-reset-straighten = Restablecer enderezar
edit-angle = { $angle }°
edit-brightness = Brillo
edit-contrast = Contraste
edit-saturation = Saturación
edit-reset-brightness = Restablecer brillo
edit-reset-contrast = Restablecer contraste
edit-reset-saturation = Restablecer saturación
edit-draw = Dibujar
edit-text = Texto
edit-shapes = Formas
edit-pixelate = Pixelar
edit-pixelate-help = Arrastra sobre la zona que quieras ocultar.
edit-strength = Intensidad
edit-area = Zona pixelada
edit-shape = Forma
edit-rectangle = Rectángulo
edit-ellipse = Elipse
edit-triangle = Triángulo
edit-line = Línea
edit-arrow = Flecha
edit-stroke = Trazo
edit-text-name = Texto: { $text }
edit-style = Estilo
edit-outline = Contorno
edit-solid = Relleno
edit-colour = Color
edit-white = Blanco
edit-black = Negro
edit-red = Rojo
edit-orange = Naranja
edit-yellow = Amarillo
edit-green = Verde
edit-blue = Azul
edit-purple = Morado
edit-thickness = Grosor
edit-outline-thickness = Grosor del contorno
edit-opacity = Opacidad
edit-pixels = { $pixels } px
edit-font = Fuente
edit-letter-size = Tamaño
edit-bold = Negrita
edit-italic = Cursiva
edit-bold-letter = N
edit-italic-letter = K
edit-to-front = Traer al frente
edit-to-back = Enviar al fondo
edit-delete = Eliminar { $object }
edit-stroke-inside = trazo
edit-text-inside = texto
edit-rectangle-inside = rectángulo
edit-ellipse-inside = elipse
edit-triangle-inside = triángulo
edit-line-inside = línea
edit-arrow-inside = flecha
edit-area-inside = zona
edit-canvas = Imagen
edit-new-text-help = Intro escribe un texto en el centro de lo que se ve.
edit-new-shape-help = Intro pone una forma en el centro de lo que se ve.
edit-new-area-help = Intro pixela una zona en el centro de lo que se ve.
edit-object-help = Las flechas lo mueven. Con Mayús cambian su tamaño y con Alt lo giran. Supr lo elimina.
edit-line-help = Las flechas la mueven. Con Mayús mueven su extremo. Supr la elimina.
edit-area-help = Las flechas la mueven. Con Mayús cambian su tamaño. Supr la elimina.
edit-leave-title = ¿Guardar los cambios?
edit-leave-text = { $name } tiene cambios sin guardar.
edit-leave-stay = Quedarse
edit-leave-discard = Descartar
edit-leave-save = Guardar…
shortcut-edit = E
shortcut-undo = Ctrl+Z
shortcut-redo = Ctrl+Y

# Impresión. Los nombres de las impresoras son los de Windows.
print-title = Imprimir
print-preview = Vista previa
print-printer = Impresora
print-copies = Copias
print-copies-wrong = Escribe un número del 1 al { $most }.
print-orientation = Orientación
print-portrait = Vertical
print-landscape = Horizontal
print-size = Tamaño
print-fit = Ajustar a la página
print-actual = Tamaño real
print-accept = Imprimir
print-close = Cerrar
print-cut = A tamaño real la imagen es más grande que el papel. Solo se imprimirá el centro.
print-no-printer = No hay ninguna impresora disponible.
print-no-printer-help = Agrega o conecta una impresora en Windows y vuelve a intentarlo.
print-offline = La impresora no está conectada. Imprimirá cuando lo esté.
print-paused = La impresora está en pausa. Imprimirá cuando la reanudes en Windows.
print-no-paper = La impresora no tiene papel.
print-stuck = La impresora necesita tu atención.
print-sending = Enviando a la impresora…
print-waiting = Esperando a que se envíe a la impresora la imagen anterior…
print-asking = La impresora te está preguntando algo en su propia ventana…
print-needs-user = La impresora necesita preguntarte algo. Vuelve a esta ventana.
print-needs-front = La impresora necesita preguntarte algo. Pulsa Mostrar para verlo.
print-show = Mostrar
print-leaving = La ventana se cerrará cuando la impresora tenga todo. Ciérrala otra vez para no imprimir.
print-sent = Se envió a { $printer }
# Le sigue un motivo.
print-not-sent = { $printer } no pudo imprimir la imagen.
print-gone = La impresora ya no está disponible.
print-no-service = El servicio de impresión de Windows no está activo.
print-no-room = No hay suficiente memoria o espacio en la unidad.
print-no-folder = La carpeta del archivo no existe.
print-no-answer = La impresora no dijo por qué. Revísala en Windows y vuelve a intentarlo.
print-crashed = El controlador de la impresora, que es de su fabricante, dejó de funcionar.
print-silent = El controlador de la impresora, que es de su fabricante, no responde.

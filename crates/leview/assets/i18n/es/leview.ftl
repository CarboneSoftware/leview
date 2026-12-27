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

# Ayuda de XML Atlas

XML Atlas abre rápidamente archivos XML grandes y muestra cada uno como árbol, cuadrícula y texto fuente.
Las tres vistas muestran el mismo documento: los cambios que haga en una se reflejan en las otras dos.

## Abrir archivos

- Archivo > Nuevo (Ctrl+N) crea un documento sin título. Al guardarlo, se le pedirá un nombre.
- Use Archivo > Abrir (Ctrl+O), suelte los archivos en la ventana o indique sus nombres en la línea de comandos. En macOS también puede hacer doble clic en ellos en el Finder o soltarlos sobre el icono del Dock.
- Cada archivo se abre en su propia pestaña. Ctrl+Tab y Ctrl+Mayús+Tab cambian de pestaña; Ctrl+W cierra la actual. Archivo > Abrir recientes muestra los últimos archivos abiertos.
- Los archivos con una codificación distinta de UTF-8 (Latin-1, UTF-16 y otras) se abren y se guardan en su propia codificación.
- Un archivo se abre aunque no esté bien formado. La lista de problemas bajo el texto fuente indica los errores; haga clic en uno para ir a él.
- Si otro programa modifica el archivo abierto, un aviso sobre las vistas ofrece recargarlo.
- Si el archivo está minificado y tiene los elementos en una sola línea larga, se abre con el ajuste de línea activado y un aviso que ofrece darle formato o mostrarlo con formato sin cambiarlo.

## Archivos JSON y TOML

- Un archivo terminado en `.json`, `.geojson`, `.jsonld` o `.webmanifest` se abre como JSON;
  uno terminado en `.toml`, y `Cargo.lock`, como TOML. Archivo > Nuevo JSON y Nuevo TOML
  crean un documento vacío.
- JSON es estricto: un comentario o una coma final son un error. Un archivo con errores se
  abre de todos modos.
- El árbol de un archivo TOML sigue su disposición: cada `[table]` y `[[table]]` es una fila.
- Al seleccionar una matriz de objetos, o una `[[table]]`, la cuadrícula muestra una columna
  por clave.
- En el árbol, Intro o un doble clic cambia un valor y F2 cambia el nombre de una clave;
  Supr, Ctrl+D y Alt+Mayús+Arriba y Abajo eliminan, duplican y mueven. Editar > Valor ofrece
  las mismas acciones. En la cuadrícula, F2 o un doble clic editan una celda.
- Una cadena sigue siendo una cadena. Otro valor admite cualquier valor que escriba, como
  `null`, `5` o `"text"` entre comillas. Los miembros y elementos nuevos se añaden en el
  texto fuente.
- Al eliminar una tabla TOML se van sus claves, las tablas que contiene y el comentario que
  está justo encima. De las tablas, solo las `[[tables]]` se pueden duplicar y mover.
- Dar formato y Compactar funcionan con JSON, no con TOML. XPath, el diagrama, las
  referencias, los esquemas, aplicar diferencias y fusionar son solo para XML.
- Al comparar dos archivos JSON o TOML se comparan sus datos: el formato y el orden de las
  claves no son diferencias, y un comentario TOML tampoco.

## Los menús

- Archivo: crear, abrir, guardar y cerrar archivos, abrir la configuración y salir.
- Editar: deshacer y rehacer, usar el portapapeles, buscar y reemplazar. En Elemento puede cambiar el nombre, eliminar, duplicar y mover un elemento hacia arriba o hacia abajo.
- Ver: cambiar la disposición, los paneles visibles, las opciones del árbol, el ajuste de línea, la vista dividida, la barra de herramientas, la fuente y el tema.
- Navegar: subir y bajar un nivel, ir al destino de una referencia o a una línea, cambiar de pestaña y gestionar marcadores.
- Herramientas: XPath, Comparar con, Comparar con una revisión, Dar formato, Compactar y Referencias.
- Las opciones no disponibles aparecen en gris. Sitúe el puntero sobre una para ver el motivo.

## La barra de herramientas

Bajo el menú están Nuevo, Abrir, Guardar, Cortar, Copiar, Pegar, Deshacer, Rehacer, Buscar, XPath, Subir un nivel, Bajar un nivel, Dar formato y Diagrama. Sitúe el puntero sobre un botón para ver su nombre. Ver > Barra de herramientas permite ocultarla.

## El árbol

- Muestra los elementos, con sus atributos y su texto en filas independientes. Desactive Ver > Atributos en el árbol para ocultar las filas de atributos.
- Haga clic en un elemento para seleccionarlo: la cuadrícula muestra sus hijos y el texto fuente resalta el elemento.
- Use las flechas para desplazarse y expandir el árbol; Inicio, Fin, RePág y AvPág permiten dar saltos. Alt+Arriba sube al elemento padre y Alt+Abajo baja al elemento seleccionado.
- Haga clic con el botón derecho en un elemento para cambiar su nombre (F2), eliminarlo (Supr), duplicarlo (Ctrl+D) o moverlo hacia arriba o abajo (Alt+Mayús+Arriba y Alt+Mayús+Abajo). Editar > Elemento ofrece las mismas acciones.

## La cuadrícula

- Cada fila representa un hijo del elemento seleccionado. Las columnas corresponden a sus atributos (`@name`) y elementos hijos. Una celda que representa elementos hijos muestra su nombre y cuántos hay.
- Una celda vacía indica un valor vacío; una celda rayada indica que la fila no tiene ese atributo o elemento hijo.
- Haga clic en una cabecera para ordenar por esa columna y otra vez para invertir el orden. `#` restablece el orden del documento. Haga clic con el botón derecho en una cabecera para ocultar columnas.
- Haga doble clic en una fila o pulse Intro para abrirla. Retroceso vuelve al elemento padre.
- Haga clic en una celda y pulse F2 para editar su valor. Si supera los 100 000 caracteres, edítelo en el texto fuente. El panel de celda situado junto a la cuadrícula muestra la celda seleccionada completa, hasta 100 000 caracteres; *Copiar valor completo* permite copiar valores más largos. Puede ocultar el panel desde Ver.

## El diagrama

- Ver > Diagrama (Ctrl+Mayús+D) muestra la estructura del documento en lugar de la cuadrícula. Hay un recuadro por ruta de nombres de elementos, como `orders/order/items/item`. Indica cuántos elementos comparten esa ruta, los nombres de sus atributos y la palabra `texto` si contienen texto. La estructura se lee al abrir el diagrama por primera vez y se vuelve a leer poco después de cada edición.
- Haga clic en un recuadro para seleccionar el primer elemento con esa ruta; repita el clic o pulse F3 para ir al siguiente. El diagrama marca el recuadro del elemento seleccionado en el árbol, la cuadrícula o el texto fuente.
- El círculo a la derecha del recuadro contrae sus hijos o los vuelve a expandir. Cada pestaña recuerda qué partes están contraídas.
- Arrastre el diagrama o use la rueda para desplazarse; Ctrl+rueda cambia el zoom y Ctrl+0 vuelve al 100 %.
- Si un elemento se anida en otro del mismo nombre (por ejemplo, secciones dentro de secciones), hay una ruta por nivel de profundidad. El diagrama muestra las primeras 2000 rutas e indica si hay más.

## El texto fuente

- El texto fuente se muestra con colores. Escriba como en cualquier editor: el árbol y la cuadrícula se actualizan.
- Al hacer clic en una línea, se selecciona su elemento en el árbol.
- Alt+Z activa o desactiva el ajuste de línea. Las líneas muy largas se pueden leer hasta el final en ambos modos.
- Ver > Vista con formato muestra el documento sangrado, como lo escribiría Dar formato, sin cambiar ni un byte del archivo. No se puede escribir en ella: Mostrar el texto del archivo, en el aviso de arriba, vuelve al texto. Los números de al lado cuentan sus filas; la barra de estado sigue indicando la línea y la columna del archivo. Copiar copia las filas tal como se ven.
- Ver > Fuente… permite elegir la tipografía, el estilo y el tamaño para el texto fuente, el árbol y la cuadrícula. Solo se muestran fuentes monoespaciadas.
- Ver > Dividir, o Dividir en el menú contextual del texto, muestra el documento en otra vista encima, debajo, a la izquierda o a la derecha de la última usada: hasta 4 vistas, cada una con su propio desplazamiento. El árbol, la cuadrícula, Buscar e Ir a la línea actúan en la vista donde se hizo clic o se escribió por última vez, cuyo encabezado aparece resaltado. El botón de dividir de la esquina superior derecha del texto hace lo mismo: un clic divide hacia la derecha y Alt+clic hacia abajo. Cada vista tiene entonces un encabezado con el nombre del archivo. Arrastre los bordes entre las vistas; la cruz junto al nombre cierra una vista.

## Referencias

- Esta función sirve para archivos con referencias propias descritas en archivos de reglas. Está desactivada hasta que active Herramientas > Referencias > Resolver referencias.
- Archivo > Configuración > Referencias muestra los archivos de reglas. Importe uno o cree uno nuevo, actívelo e indique en «Usar para» a qué documentos se aplica: `catalog*.xml` por nombre, `*/XML/*catalog.xml` por ruta o `*` para todos. Si varios coinciden con un documento, se usa el primero de la lista.
- Un archivo de reglas situado junto al archivo XML no se usa automáticamente: impórtelo.
- Editar (en la lista) o Editar reglas (en la vista previa) abre el archivo de reglas. Debajo se indican los errores con sus líneas y cuántas veces coincide cada regla en el documento actual. Insertar añade una plantilla en la posición del cursor; Ctrl+S en este editor guarda las reglas, no el documento. La cabecera de la vista previa muestra el resultado de la comprobación; haga clic en ella para editar las reglas.
- Por ejemplo, `{"includes": [{"element": "Include", "attribute": "src"}], "contexts":
  {"Shared": {"path": "/Doc/Shared"}}}` hace que `<Include src="Shared:Parts"/>` represente el elemento `Parts` dentro de `/Doc/Shared`. `includes` indica qué elementos son referencias y qué atributo señala su destino; `contexts` asigna una ubicación a los nombres que preceden a los dos puntos.
- F12 lleva al destino de la referencia seleccionada. Las referencias sin destino aparecen en la lista de problemas.
- Herramientas > Referencias > Vista previa con referencias resueltas muestra el elemento seleccionado con sus referencias resueltas; Árbol de vista previa lo muestra como árbol. El archivo no se modifica.

## Buscar y reemplazar

- Ctrl+F abre la búsqueda y Ctrl+H abre la búsqueda con reemplazo. Intro o F3 va a la coincidencia siguiente; Mayús+Intro o Mayús+F3 va a la anterior. La barra de búsqueda ofrece Distinguir mayúsculas y minúsculas y Palabra completa.
- Reemplazar inserta el texto tal como se escribe, incluso en etiquetas y nombres. Si el documento deja de estar bien formado, la barra de estado lo indica y la lista de problemas muestra dónde; Ctrl+Z deshace el cambio. Reemplazar todo se deshace en un solo paso.

## XPath

- Herramientas > XPath (Ctrl+Mayús+X) abre una barra de consulta para expresiones XPath 1.0, como `//order[@status='open']`, `count(//item)` o `//order[@id='42']/customer/name`. Pulse Intro para ejecutar la consulta. El botón de lista muestra las expresiones ejecutadas anteriormente. Si el campo está vacío, Tab inserta el ejemplo que se muestra. Mientras escribe, la barra indica si la expresión es válida. Si hay un error, se enmarca la expresión en rojo, se subraya el punto del error y se indica qué se esperaba allí.
- Los nodos seleccionados por la consulta se muestran abajo con su línea, ruta y valor. Haga clic en uno para ir a él; mientras la barra esté abierta, F3 y Mayús+F3 recorren los resultados. Si el resultado es un número, un texto o un valor booleano (verdadero o falso), se muestra en la barra.
- Mientras se ejecuta una consulta larga aparece un indicador de actividad. Pulse Detener para interrumpirla. Tras una edición, Intro vuelve a ejecutar la consulta.
- Los nombres sin prefijo también coinciden con elementos del espacio de nombres predeterminado del elemento raíz. El espacio en blanco entre elementos no cuenta como nodo.

## Esquemas

- Un documento que nombra su esquema XML en `xsi:schemaLocation` o
  `xsi:noNamespaceSchemaLocation` se comprueba solo: al abrirlo y tras cada pausa al
  escribir. Una ubicación relativa se busca en la carpeta del documento.
- Los errores van a la lista de problemas, precedidos de *Esquema:*, en el elemento o
  atributo al que se refieren. La barra de estado dice *Válido*, cuántos errores de esquema
  hay o *Sin esquema*; un clic lleva al primer error o a Configuración > Esquemas.
- Configuración > Esquemas lista esquemas que se usan en lugar del que nombra un documento:
  Añadir… uno e indicar sus documentos en «Usar para», como con los archivos de reglas. Se
  usa el primero activado que nombra el documento.
- No se descarga nada. Un esquema que importa `https://…` se lee de una copia local: asigne
  el inicio de la dirección a una carpeta en Direcciones web.
- `xml-atlas-cli validate FILE` hace lo mismo en la línea de órdenes; `--schema` indica
  el esquema.

## Comparar archivos

- Herramientas > Comparar con… compara la estructura del documento con la de otro archivo. Un archivo y su copia con formato no presentan diferencias: se ignoran los espacios en blanco entre etiquetas, el orden de los atributos, las comillas, los finales de línea, la codificación y las distintas maneras de escribir un mismo carácter.
- Herramientas > Comparar pestañas (Ctrl+Mayús+M) compara dos pestañas abiertas: elija la
  segunda con Ctrl+clic, o use Comparar con en el menú contextual de una pestaña. En XML, una
  diferencia se puede aplicar en cualquiera de los dos sentidos.
- Herramientas > Comparar con una revisión… compara el documento con una versión anterior del archivo en Git. Elija el índice, el archivo en el disco o un commit de la lista, ordenada del más reciente al más antiguo. Solo se lee de Git; el repositorio no se modifica.
- Las diferencias se enumeran a la izquierda y se marcan en ambos árboles y textos fuente: un signo más verde para lo que solo está a la derecha, un signo menos rojo para lo que solo está a la izquierda y una virgulilla ámbar para lo que ha cambiado. Haga clic en una diferencia o pulse F8 para ir a la siguiente y Mayús+F8 para ir a la anterior. Los árboles se expanden hasta mostrarla.
- Ignorar comentarios e Ignorar instrucciones de procesamiento, encima de los textos fuente, repiten la comparación sin incluir esos contenidos.
- Desplazar juntos, activado de forma predeterminada, mantiene ambos lados en el mismo lugar: al desplazar un texto se desplaza el otro, y un elemento elegido en un árbol también se elige en el otro. Donde una parte solo está en un lado, el otro espera mientras pasa.
- Aplicar desde el otro archivo modifica el documento para que la diferencia seleccionada coincida con ese archivo. Aplicar todas incorpora todas las diferencias en un paso. Solo cambia el documento actual; el otro archivo o revisión es de solo lectura. Cada operación se puede deshacer y la comparación se actualiza al cambiar el documento. Un elemento presente solo en uno de los lados se aplica entero.
- Ambos textos fuente son de solo lectura. Cerrar comparación vuelve al documento. La comparación pertenece a su pestaña y se cierra con ella.
- Herramientas > Fusionar archivos… combina dos archivos, la versión local y la entrante, en uno nuevo. Opcionalmente se puede indicar la base: la versión anterior común. El resultado se abre en una pestaña nueva y parte de la versión local. La fusión no modifica los archivos. Elija cada archivo con su botón o escriba o pegue su ruta; deje Base en blanco para fusionar solo dos archivos.
- Si hay base, se incorporan los cambios exclusivos de la versión entrante; hay conflicto cuando ambas versiones han modificado lo mismo de forma distinta.
- Sin base no se sabe qué ha modificado cada parte, por lo que toda diferencia es un conflicto. Usar la local en todos y Usar la entrante en todos resuelven de una vez los conflictos pendientes.
- Los archivos se muestran uno al lado del otro y el resultado debajo. A la izquierda se enumeran los cambios y conflictos. Las flechas recorren los conflictos pendientes; F8 y Mayús+F8 recorren toda la lista. Para resolver un conflicto, elija Base, Local o Entrante. Si ambas versiones han añadido algo, las opciones «Ambas» conservan las dos aportaciones.
- Mientras quede un conflicto pendiente, no se puede editar ni guardar el resultado. Una vez resueltos todos, puede editarlo a mano; deshaga esas ediciones si necesita cambiar una elección. Guardar resultado solicita un archivo y sugiere el local. El resultado puede sobrescribir el archivo local tras la confirmación del sistema, pero nunca la base ni el archivo entrante.

## Fusionar con Git

Git puede usar XML Atlas para resolver conflictos en archivos XML. XML Atlas no cambia la configuración de Git. Ejecute estas órdenes una vez en el repositorio (añada `--global` para aplicarlas a todos sus repositorios):

- `git config merge.tool xml-atlas`
- `git config mergetool.xml-atlas.cmd 'xml-atlas --merge "$BASE" "$LOCAL" "$REMOTE" -o "$MERGED"'`
- `git config mergetool.xml-atlas.trustExitCode true`

Si una fusión se detiene por un conflicto, ejecute `git mergetool` con los archivos XML, por ejemplo `git mergetool -- orders.xml`. Si no indica ningún nombre, Git ofrece todos los archivos en conflicto, incluidos los que no son XML.

- La fusión se abre en una ventana independiente, aunque XML Atlas ya se esté ejecutando. Resuelva los conflictos, pulse Guardar resultado y cierre la ventana. El resultado se escribe sin preguntar en el archivo que espera Git.
- Git solo considera resuelto el conflicto si ha guardado el resultado en ese archivo. Si cierra la ventana sin guardar, el archivo sigue en conflicto.
- Si ambas ramas añadieron el archivo, no existe una base y la fusión se hace sin ella. Al hacer un rebase, la versión local corresponde a la rama sobre la que se reaplican los cambios.
- `xml-atlas` debe estar en el PATH. En macOS, use la ruta completa en la orden; por ejemplo, `/Applications/XML Atlas.app/Contents/MacOS/xml-atlas` entre comillas. Git conserva una copia del archivo con el sufijo `.orig`, salvo que `mergetool.keepBackup` tenga el valor `false`.

Git también puede fusionar archivos XML automáticamente al fusionar ramas si no hay conflictos:

- `git config merge.xml-atlas.driver 'xml-atlas-cli merge3 %O %A %B -o %A'`
- En el archivo `.gitattributes` del repositorio, añada la línea `*.xml merge=xml-atlas`.
- Si hay un conflicto, el archivo queda tal como está en su rama. No se incorpora nada de la otra rama, ni siquiera los cambios sin conflicto. No añada el archivo al índice tal como está: ejecute `git mergetool`.

## Dar formato

- Herramientas > Dar formato (Ctrl+I) aplica sangría al documento; solo cambia el espacio en blanco entre etiquetas. El texto, el contenido mixto y `xml:space="preserve"` se conservan.
- Herramientas > Compactar coloca todo el documento en una línea.
- Herramientas > Opciones de formato permite configurar la sangría, los tabuladores y el número de atributos por línea, así como decidir si se eliminan los comentarios y los espacios de los extremos del texto.
- Cada operación de formato se puede deshacer en un solo paso.

## Deshacer y guardar

- Ctrl+Z deshace y Ctrl+Y o Ctrl+Mayús+Z rehace, incluso después de dar formato.
- Ctrl+S guarda el documento y Ctrl+Mayús+S permite guardarlo con otro nombre. El guardado es atómico: si falla, el archivo anterior queda intacto. Solo se modifica lo que haya cambiado; se conservan la marca de orden de bytes y los finales de línea.
- Si hay cambios sin guardar, se pide confirmación antes de cerrar la pestaña o la ventana.

## Teclado

- Ctrl+N: nuevo; Ctrl+O: abrir; Ctrl+S: guardar; Ctrl+Mayús+S: guardar como; Ctrl+W: cerrar pestaña; Ctrl+Q: salir
- Ctrl+Tab y Ctrl+Mayús+Tab: pestaña siguiente y anterior
- Ctrl+Z: deshacer; Ctrl+Y o Ctrl+Mayús+Z: rehacer; Ctrl+I: dar formato
- Ctrl+F: buscar; Ctrl+H: reemplazar; F3 y Mayús+F3: coincidencia siguiente y anterior
- Ctrl+Mayús+X: XPath; con la barra abierta, F3 y Mayús+F3 recorren sus resultados
- Ctrl+Mayús+D: diagrama; tras hacer clic en un recuadro, F3 va al siguiente elemento de ese recuadro
- Alt+Arriba y Alt+Abajo: subir y bajar un nivel; Alt+Mayús+Arriba y Alt+Mayús+Abajo: mover un elemento
- F2: cambiar el nombre (árbol) o editar una celda (cuadrícula); Supr: eliminar; Ctrl+D: duplicar
- F12: ir al destino de la referencia; Alt+Z: ajuste de línea; F1: esta ayuda

En macOS se usa Cmd en lugar de Ctrl.

## Agentes de IA

Un agente como Claude Code puede trabajar con archivos XML a través de XML Atlas mediante el protocolo MCP (Model Context Protocol):

- Para trabajar con archivos sin abrir una ventana: `claude mcp add xml-atlas -- xml-atlas-cli mcp --root "$PWD"`.
- Para trabajar con las pestañas abiertas en esta ventana, active Permitir agentes de IA (MCP) en Archivo > Configuración y ejecute `claude mcp add xml-atlas-window -- xml-atlas-cli mcp --window --root "$PWD"`. Cada cambio del agente queda seleccionado y se indica en la barra de estado; Ctrl+Z lo deshace. Un agente no puede cerrar una pestaña con cambios sin guardar.

Ejecute el comando en la carpeta en la que debe trabajar el agente. Un agente solo abre, guarda y lee esquemas dentro de las carpetas que se le indican: `--root` para leer y escribir, `--read-root` solo para leer, tantas veces como haga falta. Una pestaña que usted abrió puede guardarla en su lugar, esté donde esté el archivo.

Los agentes pueden leer elementos, tablas de elementos hijos, líneas de texto, coincidencias de búsqueda, problemas y resultados de XPath. Pueden modificar texto, atributos y nombres, eliminar, duplicar, mover, reemplazar, dar formato, deshacer y guardar.

## Configuración

Archivo > Configuración… (Ctrl+,) reúne todos los ajustes en una ventana: apariencia, localización, vistas, referencias, esquemas, opciones de formato, actualizaciones y agentes de IA. Los cambios se aplican de inmediato. En Apariencia se muestra un ejemplo de cada tema; haga clic en uno para usarlo.

El campo de arriba busca un ajuste en todas las secciones por su nombre o descripción; Esc lo vacía. Un ajuste que no tiene su valor predeterminado lleva una barra a la izquierda; haga clic derecho y elija Restablecer este ajuste para devolverlo.

En Localización, *Language / Sprache* permite elegir inglés (el idioma predeterminado), alemán, japonés, francés, español o el idioma del sistema.

## Temas

Un tema se compone de un modo y un estilo. El modo (Usar el tema del sistema, Claro u Oscuro) elige claro u oscuro; el estilo elige el aspecto de cada uno: XML Atlas (el predeterminado), Clásico como en la versión 1.0, Nativo o uno de sus archivos de tema. Nativo se parece a su sistema: Windows 11, macOS, Breeze de KDE o Adwaita de GNOME, y usa el color de acento del sistema para la selección en Windows, macOS y Linux. También usa la fuente del sistema para los menús, los botones y las etiquetas; el texto, el árbol y la cuadrícula conservan la fuente elegida en Ver > Fuente. Ambos están en Ver > Tema y en Configuración > Apariencia.

Ver > Tema > Guardar una copia de este tema escribe el tema mostrado en un archivo de la carpeta de temas, `themes/` junto a `settings.toml`, lo elige y abre la carpeta. Edite el archivo en un editor de texto: al volver a XML Atlas, este vuelve a leer el archivo. El nombre del archivo es el nombre del estilo. Ver > Tema > Abrir la carpeta de temas abre la carpeta.

El archivo tiene una parte `[light]` (claro) y una parte `[dark]` (oscuro). Cada línea da un color por su nombre, como `"#rrggbb"`, o `"#rrggbbaa"` con transparencia:

- La ventana: `panel` (menús, barras de herramientas, barra de estado, diálogos), `view` (árbol, cuadrícula, panel de celda, texto), `stripes`, `field` (campos de texto), `separator`, `text`, `weak_text`, `button`, `button_hover`, `button_active`, `selection`, `selection_text`, `link`, `warning`, `error`.
- El XML del texto y los iconos del árbol: `code`, `tag`, `attribute_name`, `attribute_value`, `comment`, `punctuation`.
- Las vistas: `selected_element`, `marked_item`, `marked_item_outline`, `text_selection`, `hatch` (celdas de la cuadrícula que faltan en una fila), `active_view` (el texto dividido), y `added`, `removed`, `changed` (una comparación).

Una parte `[shape]`, igual para claro y oscuro, indica las esquinas y los espacios en píxeles, de 0 a 24: `corner_radius`, `window_corner_radius`, `item_spacing_x`, `item_spacing_y`, `button_padding_x` y `button_padding_y`.

Un color que falta es el de XML Atlas, y los matices de la selección siguen su `selection`. Una línea que no se puede leer se omite, y la barra de estado indica cuál.

## Actualizaciones

Una vez al día, XML Atlas consulta en GitHub la última versión publicada. Si hay una más reciente, la barra de estado muestra un único aviso con un enlace a la página de descarga. Si se instaló como Flatpak, se actualiza desde el centro de software o con `flatpak update`. La consulta solo envía la versión del programa; no se descarga ni instala nada a menos que haga clic. Sin conexión no se muestra ningún aviso. Ayuda > Buscar actualizaciones ahora hace la consulta de inmediato e indica también si ya tiene la última versión. Puede desactivar la comprobación diaria en Archivo > Configuración > Actualizaciones.

Si instaló XML Atlas desde el `.deb`, el `.rpm`, el MSI para el usuario actual o el DMG, el aviso también ofrece Descargar e instalar…. El paquete se guarda en la carpeta de descargas tras verificar que su SHA-256 coincide con el publicado en GitHub. Se abre con el instalador del sistema, que solicita los permisos necesarios. En Linux, reinicie XML Atlas cuando termine el instalador. En Windows y macOS, pulse primero Cerrar e instalar…: XML Atlas pregunta por los cambios sin guardar, se cierra y abre el instalador (en macOS, arrastre la aplicación a Aplicaciones). Si usa el zip o el MSI instalado para todos los usuarios, solo se muestra el enlace. Si ningún instalador puede abrir el paquete, se abre la página de descarga.

La disposición, el tema, las opciones de vista, la fuente del texto, las opciones de formato y los archivos recientes se guardan en `xml-atlas/settings.toml`, en la carpeta de configuración del sistema. También se recuerdan los tamaños de la ventana y de los paneles; Ver > Disposición > Restablecer disposición devuelve a los paneles su tamaño inicial.

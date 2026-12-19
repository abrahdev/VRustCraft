# Vivecraft: referencia de comportamiento para VR (clean-room)

> **Naturaleza del documento.** Especificación de comportamiento elaborada únicamente a partir de documentación pública de Vivecraft (sitio oficial, README, wiki, notas de versión, issues y pull requests públicos). No se ha copiado, traducido ni parafraseado código fuente, y no se describe implementación interna. Es una referencia de producto, no una especificación oficial de Vivecraft.
>
> **Fecha de consulta:** 18 de diciembre de 2026. **Versión de referencia:** Vivecraft `26.3-1.3.19` (mod Fabric/Quilt/Forge/NeoForge); las notas históricas se marcan como tales. La wiki oficial es un stub que remite a la documentación del sitio [21]. Las URLs consultadas están al final.
>
> **Estado de VRustCraft:** ninguna build VR se ha probado en visor físico (ver `DEVICE_TEST.md` y `REVIEW.md`). El único código derivado de Vivecraft es el crate aislado `crates/vr-vivecraft-options`, **LGPL-3.0-or-later** y derivado/portado (no clean-room; ver `PORTING-PLAN.md`, `THIRD_PARTY_NOTICES.md` y `LICENSES/IMPORTS`), que no forma parte de este informe de comportamiento.

## 1. Arranque VR: qué ve el usuario

- **Requisitos:** Minecraft Java Edition, Java, Steam + SteamVR configurado y un visor compatible con SteamVR (o emulador SteamVR para visores móviles). No se soportan gamepads; sí teclado/ratón en modo Seated. [2][3][4]
- **Dos formatos:** instalador independiente con perfiles separados VR y 2D/Non-VR (versiones antiguas), o mod Fabric/Quilt/Forge/NeoForge con Non-VR incluido en el mismo jar (continuación oficial actual). [2][11][12][14]
- **Mod moderno:** arranca en modo Non-VR por defecto; el menú principal ofrece el interruptor/botón de VR (descrito como «VR: Off/On» o «Non-VR/VR mode» en documentación de usuario y notas). Al activarlo se muestra el mensaje «Connecting to VR Runtime». [12][14][17]
- **Instalador independiente:** el perfil VR arranca directamente en VR tras pulsar Play; el perfil 2D no usa el visor. [2]
- **Tras conectar con el runtime:** el usuario entra en el menú principal de Minecraft dentro del visor, con el fondo de mundo prefabricado de Vivecraft («menu world») y la interfaz de Minecraft; los botones se manejan con el puntero del mando principal. [3][10][15]
- **Cambio en caliente:** desde 1.0.0 se puede alternar VR/Non-VR sin reiniciar; las notas mencionan volver a Non-VR al quitarse el visor. El ajuste para mantener el juego abierto si se cierra el runtime VR es opcional. [15][16]
- **Confirmaciones y errores:** existe una confirmación al entrar en modo Seated (Escape la cancela). Si falta el runtime o el visor, el usuario ve error/ventana negra (p. ej. SteamVR Error 108 «No HMD Found»). La ventana del juego debe tener foco para que funcionen teclado y entradas simuladas. [3][4][16]
- **Dependencia del servidor:** en servidores vanilla sin mod/plugin VR se puede jugar, pero no hay animaciones VR de otros jugadores, pueden bloquearse los teletransportes y cambian proyectiles/aggro; se requiere cliente y servidor modificados para la experiencia VR completa. [7]

## 2. Render estéreo y optimizaciones

- **Runtime documentado:** la vía estable descrita por el sitio y el README es OpenVR/SteamVR. El README de `26.3` marca OpenXR como no completado; el PR de OpenXR (#481) sigue en borrador y sin fusionar. [4][12][19]
- **Estéreo:** Vivecraft renderiza la escena para el visor y opcionalmente vistas adicionales para el espejo de escritorio. No hay single-pass/multiview documentado como función estable. [4][20]
- **Coste por pasadas:** el espejo Single y Dual no tiene penalización; First Person Undistorted, 3rd Person y Mixed Reality cuestan una pasada de render adicional. [4]
- **Quad Views / foveated:** propuesto en un issue abierto (2025); un comentarista del issue (fayer3) señaló que renderizar la escena más veces empeora una carga de CPU ya alta y dudó de su compatibilidad con shaders. No está implementado. [20]
- **Línea OpenXR:** el borrador explora OpenXR y Vulkan con una ruta de presentación propia; no es la ruta estable ni una promesa de rendimiento. [19]
- **Ajustes de rendimiento recomendados por la FAQ:** reducir distancia de dibujo (idealmente por debajo de 10), bajar «Render Scale» en VR Settings > Stereo Rendering, dejar el supersampling de SteamVR en 1.0 (se multiplica con el de Vivecraft), evitar shaders/texture packs y usar RAM suficiente/GC adecuado (ZGC si está disponible). [4]
- **FSR:** no aplica mientras Minecraft use OpenGL; la FAQ descarta FSR (DirectX/Vulkan). [4]
- **Compatibilidad moderna:** Sodium e Iris son compatibles; el mod añade parcheo de shaders, optimizaciones de shaders (desactivables o autodesactivadas si el shader no es compatible) y permite desactivar efectos de postprocesado. [11][14][16]
- **Resolución de UI:** desde 1.0.0 la resolución de la GUI VR es independiente de la resolución de la ventana; existen mipmaps de GUI con filtrado anisotrópico y escala de GUI VR propia. [15][17]

## 3. Cámara, roomscale, escala y origen

- **Escala del mundo:** 1 bloque de Minecraft = 1 metro. Caminar físicamente por el espacio de juego mueve al jugador en el mundo. [1]
- **Sombra del jugador:** un cuadrado proyectado en el suelo representa la posición real del jugador; el movimiento roomscale respeta las reglas de colisión de Minecraft («shadow buddy»). [3]
- **Cabeza y manos:** el HMD controla la vista y los mandos controlan las manos; el usuario puede girar/agacharse físicamente. [1][3]
- **Standing vs Seated:** Standing habilita mandos y todas las interacciones roomscale. Seated desactiva los mandos, usa ratón/teclado y deshabilita casi todo el roomscale, pero conserva funciones VR como teletransporte. Se puede estar sentado físicamente en Standing (con mandos). [3][4]
- **Origen y altura:** «Allow Origin Offset» habilita «Reset Origin», que coloca la cabeza a la altura correcta. Alternativamente, «World Scale» permite sentirse más grande o pequeño (la FAQ sugiere ~1,5 para jugar sentado con mandos). [4]
- **Límites de servidor:** algunos servidores restringen el rango de World Scale; desde 1.3.0 el cliente recibe y aplica los ajustes del servidor, con avisos si son distintos de los locales. [4][17]
- **Ajustes de escala:** «World Scale» es una opción de VR Settings; los jugadores VR remotos pueden escalarse con ella si el servidor lo permite. [4][17]
- **Cámara en estados especiales:** al hacer swim-sprint el hitbox se reduce y la vista VR baja para no atravesar bloques; agacharse y arrastrarse en roomscale se reflejan en la altura/pose. [3][9]
- **Monturas y vehículos:** se montan con clic derecho; existe desmontaje roomscale al alejarse si se desasigna el botón de desmontar, y la opción «Vehicle Rotation» decide si la vista gira con el vehículo. [3]

## 4. Locomoción y giro

- **Teletransporte:** se apunta con un arco parabólico y se suelta para teletransportarse al instante. En supervivencia consume hambre y usa un medidor de energía que se recarga. Mientras está activo impide movimiento horizontal involuntario (empujones, agua), salvo en vehículos. [3]
- **Opciones de teletransporte:** «Simulate Falling» puede desactivar el movimiento vertical; el servidor puede deshabilitar el teletransporte (el botón pasa a ser «Move Forward»). [3][7][17]
- **Cambio rápido:** mantener «Pick Block» varios segundos alterna entre teletransporte y el modo de free-move elegido. [4]
- **Free-move (joystick/trigger):** el joystick izquierdo mueve y hace strafe; el gatillo izquierdo avanza o teletransporta según ajuste. Submodos: Controller (dirección a la que apunta el mando de la mano secundaria; por defecto), HMD (dirección de la mirada) y Run-In-Place. [3]
- **Run-in-place:** se mantiene «Walk Forwards» y se balancean los brazos; la velocidad depende de la intensidad del balanceo y la dirección se basa en ambos mandos. [3]
- **Movimiento analógico:** las acciones SteamVR `Vector2` permiten caminar/strafe o caminar/rotar con joystick o touchpad; el modo de movimiento puede separarse entre suelo y vuelo. [5][15]
- **Carrera y salto:** Auto-Sprint activa correr al empujar suficientemente el joystick/gatillo, con binding de sprint alternativo; el HUD muestra un icono al correr. El salto tiene botón y también puede dispararse saltando físicamente en roomscale (requiere altura calibrada). [3]
- **Agacharse y caminar hacia bloques:** sneak con botón o agachándose físicamente; el auto-jump vanilla está desactivado por defecto y se sustituye por «Walk Up Blocks», que sube 1 bloque al empujar hacia él. [3]
- **Giro:** el joystick derecho gira el mundo si existe. Por defecto es giro por saltos (snap), con ángulo configurable; llevando el incremento al mínimo se obtiene giro suave (smooth). Desde 1.3.0 hay ajuste de velocidad de rotación suave del mundo. [3][17]
- **Mandos sin joystick:** los Vive Wands no traen giro asignado por defecto; se puede asignar la acción `Vector2 Rotate Only` al touchpad; `Rotate Left/Right` están en el menú radial. [4][5]
- **Rotaciones especiales:** «Free Rotate» (mantener y girar) y «Walkabout Rotate» (congela la rotación mientras se gira físicamente en roomscale) no vienen asignadas por defecto. [3][5]
- **Seated:** desplazamiento con WASD en la dirección de la mirada. [1]
- **Escalada, nado y barcas:** escaleras/enredaderas se trepan tocando y tirando (o teletransportándose hacia arriba si el movimiento vertical está desactivado); se nada haciendo el gesto de pecho y se rema en barca con gesto de remo. [3]
- **Items de escalada:** existen objetos opcionales tipo garras de escalada y botas de salto (acciones contextuales específicas). [3][5]

## 5. Mapeo de mandos

- **Sistema:** SteamVR Input por acciones, con bindings por defecto para Vive Wands, Oculus Touch, WMR, Index (Knuckles) y Cosmos; hardware compatible con SteamVR o emuladores para móviles. [2][3][4][5]
- **Tres conjuntos de acciones:** Global (siempre activo: menú de juego, teclado, chat, inventario, espejo de escritorio, mover cámara de 3.ª persona), In-Game (mundo sin pantallas: saltar, agacharse/desmontar, correr, atacar/minar, pick block, usar/colocar, soltar, hotbar, intercambiar manos, antorcha rápida, radial, rotaciones, teletransporte, toolbars, lista de jugadores, chat, logros, contornos de espectador, captura) y GUI (clic izq./der./medio, Shift, Alt, Ctrl, scroll). [5]
- **Tipos de entrada:** acciones booleanas (botones), `Vector1` (gatillos: avanzar, retroceder, izquierda, derecha, rotar izquierda/derecha) y `Vector2` (joystick/touchpad: caminar y strafe, caminar y rotar, scroll de hotbar, solo rotar). [5]
- **Contexto avanzado:** conjunto contextual (VR Interact, Jump Boots, Climb Claws), conjunto de teclado (Click, Shift) y conjunto Mixed Reality (pose `Camera Tracker`). Los conjuntos avanzados están ocultos por defecto y se activan en ajustes con reinicio. [5]
- **Dónde se configuran:** el usuario edita bindings en el Dashboard de SteamVR > Controller Bindings (o desde el navegador local del dashboard); los cambios se aplican al instante y se pueden guardar/compartir bindings. Vivecraft no captura mandos directamente: traduce acciones a entradas de Minecraft. [3][5]
- **Mundo vs pantalla:** hay bindings distintos para jugar y para interactuar con menús, para mantener compatibilidad con mecánicas vanilla. [3][5]
- **Zurdo:** «Reverse Hands» invierte la mano principal y requiere reiniciar; también hay opción para no invertir las entradas al invertir manos. [4][18]

## 6. Confort

- **Giro:** snap por defecto (más cómodo), con ángulo ajustable; smooth solo al llevar el incremento al mínimo o ajustar su velocidad. [3][4][17]
- **Viñeta / reducción de FOV:** opción de confort para free-move que oscurece la periferia (descrita por el desarrollador como «fade-to-black», no una máscara estática); figura entre las ayudas de locomoción de la documentación. [3][8]
- **Otras ayudas de locomoción:** reducción de velocidad, mayor inercia, modos separados de suelo/vuelo y, en teletransporte, límites/consumo y desactivación de caída simulada. [3][4][15]
- **Vehículos:** «Vehicle Rotation» permite desactivar el giro de la vista con el vehículo para evitar mareo. [3]
- **Altura y origen:** Allow Origin Offset + Reset Origin para calibrar la altura; World Scale (~1,5) como alternativa para jugar sentado con mandos; ambos dependen de que el servidor no restrinja la escala. [4]
- **Corporalidad:** agacharse físicamente activa sneak; arrastrarse en roomscale activa la pose de crawl; saltar físicamente activa salto; el ajuste de altura debe estar calibrado. [3][9]
- **Feedback de daño:** tinte rojo breve en toda la vista al recibir daño y pulso rojo lento con salud baja, porque el HUD puede ser difícil de mirar en combate. [3]
- **No hay un preset único de confort documentado:** las ayudas están repartidas entre Locomotion, VR Settings, HUD/GUI y opciones de servidor. [3][4]

## 7. UI, inventario, puntero y teclado

- **Posición del HUD:** Hand (flota sobre la mano secundaria), Wrist (lado interno del antebrazo secundario; por defecto en Standing) y Head (fijo delante de la vista; por defecto en Seated). Hay opciones de transparencia parcial y oclusión. [3]
- **Indicadores:** iconos en HUD para sprint, sneak, swim-sprint y otros estados; el sneak hace ligeramente translúcidos los brazos. [3]
- **Pantallas:** cualquier menú o pantalla abierta aparece fija delante del usuario; algunas pantallas de bloque/cofabricación aparecen flotando sobre el bloque. La interacción con pantallas se hace con el puntero de la mano principal. [3]
- **Hotbar táctil:** tocar las ranuras de la hotbar permite equipar el objeto (en versiones recientes con clic/contexto y haptics); se puede desactivar en HUD/GUI settings. El menú radial muestra el objeto de cada ranura de hotbar por defecto (configurable). [3][9][18]
- **Intercambio a la espalda:** llevar el mando principal detrás de la cabeza cambia a la primera ranura de la hotbar (o a la anterior); con el secundario se intercambian los objetos de ambas manos; desactivable en Interaction Settings. [3]
- **Menú radial:** cualquier keybind se puede colocar en el menú radial, con opciones de comportamiento; funciona como acceso a atajos poco frecuentes en VR. [3]
- **Comandos rápidos:** botón en el menú de pausa con comandos/chat predefinidos y personalizables en VR Settings. [3]
- **Teclado VR:** dos tipos, Physical (pulsar botones 3D) y Pointer (puntero láser a dos manos); se elige en HUD/GUI settings. Se abre automáticamente al pulsar un campo de texto o con pulsación larga del binding Game Menu. [3]
- **Teclado y layout:** las teclas disponibles se configuran en `.minecraft/optionsviveprofiles.txt` (`KeyboardKeys`, `KeyboardKeysShift`); hay acciones reasignables para clic y modificadores (Shift/Alt/Ctrl). Avisa si la ventana no tiene foco. [3][5]
- **Inventario y chat:** usan las pantallas vanilla adaptadas a VR; el inventario se abre con la acción Global correspondiente y el chat con su acción; los menús de contenedores/crafteo pueden anclarse sobre el bloque. [3][5]

## 8. Interacción con bloques, objetos y armas

- **VR Interact contextual:** al tocar un bloque o entidad que admita clic derecho, los botones de VR Interact de ese mando (por defecto grips y triggers) ejecutan la acción de clic derecho en ese objetivo en vez de su función normal. Bloques compatibles muestran contorno blanco; entidades como monturas dan un pequeño haptic. [3]
- **VR Interact en ambas manos:** cubos llenables al mojarlos en agua, y cambio de ranura de hotbar con la mano principal. [3]
- **Minar y atacar:** se mina/golpea balanceando los brazos (roomscale) o con el botón de ataque. El minado roomscale es un ajuste y solo aplica en supervivencia. [3]
- **Reglas de daño/alcance:** importa el objeto usado, la situación y los ajustes; el daño usa el valor del objeto en la mano principal aunque se golpee con la secundaria; golpear más fuerte aumenta el daño hasta un límite; la colisión suele estar en la punta del objeto (sin colisión de malla). espada/tridente amplían el alcance contra monstruos, no contra bloques ni jugadores. [3]
- **Arma vs minado:** el minado roomscale se desactiva con espada o tridente equipados. [3]
- **Arco a dos manos:** por defecto, con arco en cualquiera de las manos, el arco aparece en la secundaria y las flechas en la derecha; se engancha físicamente la flecha, se mantiene Attack para tensar, se apunta y se suelta para disparar. [3]
- **Opciones de arco:** existe ajuste de servidor para invertir el sentido del arco roomscale y multiplicadores de headshot; 1.3.0 corrigió la puntería y la aparición de flechas/proyectiles delante de la mano que atravesaban entidades cercanas. [15][16][17]
- **Comer y beber:** llevar comida a la cara; para beber hay que inclinar el recipiente hacia arriba. [3]
- **Escudo, dual wield y puertas:** el bloqueo físico con escudo, atacar mientras se bloquea y el dual wielding dependen de servidor actualizado (1.2.0/1.3.0); golpear puertas/vallas las abre (1.2.0). [16][17]
- **Crawl y cuerpos:** el crawl roomscale requiere soporte de servidor/versión; el cuerpo VR (incluido full body tracking, 1.2.0) solo lo ven clientes con Vivecraft y servidor/plugin compatible. [7][9][16]
- **Cultivos y otras interacciones:** la documentación histórica menciona agricultura roomscale, y la lista oficial incluye interacciones contextuales para puertas, pistones, palancas, animales y cubos. [1][3]

## 9. Modos de render, espejo y «passthrough»

- **Modo VR / Non-VR:** alternables en caliente en el mod; el instalador standalone usa perfiles separados. [2][15]
- **Espejo de escritorio:** modos Single y Dual (sin coste extra) y First Person Undistorted, 3rd Person y Mixed Reality (pasan por una pasada adicional). Se ciclan con F5 o se eligen en VR Settings > Stereo Rendering. [4]
- **Mixed Reality Cam:** es un modo de captura/composición para escritorio, no passthrough de cámara en el visor. Se elige «Mixed Reality» como Display Mirror y se coloca la cámara con hotkeys, con la acción «Move 3rd Person Camera», o con un tercer mando/tracker. [5][6]
- **Vista Mixed Reality:** por defecto 4 paneles: primer plano (arriba izq.), fondo (abajo izq.), máscara alfa opcional (arriba der.) y vista del jugador (abajo der.). El plano que separa primer plano y fondo es la posición del HMD. [6]
- **Clave cromática:** el área no renderizada del primer plano es negro puro (0,0,0), usable como chroma key; el color clave es configurable y también puede usarse la máscara alfa. La translucidez del primer plano no está soportada. [6]
- **Cámara externa:** se puede usar una cámara fija, un tracker, o cargar un `externalcamera.cfg` de Unity; el FOV se ajusta con un slider en Stereo Rendering. [6]
- **Passthrough real:** no está documentado como función estable de Vivecraft. Un comentarista del PR abierto de OpenXR menciona haber hecho funcionar passthrough experimental en Steam Frame para funciones propias; no está fusionado y no debe asumirse en la especificación base. [19]

## 10. Configuración y compatibilidad

- **Menú VR Settings:** dentro del juego, con búsqueda (1.3.0) y submenús documentados como Locomotion, Stereo Rendering, HUD/GUI, Interaction, Player Model, Radial Menu y Postprocessing. [3][16][17]
- **Archivo de opciones:** las opciones VR se guardan por perfil en `.minecraft/optionsviveprofiles.txt`; algunas claves (p. ej. teclado) se editan allí. [3]
- **Bindings:** se configuran en SteamVR Input; los conjuntos avanzados requieren activar la opción y reiniciar. [5]
- **Opciones destacadas:** desactivar postprocesado, desactivar manos en primera persona, mantener bindings In-Game en menús, desactivar modificaciones del menú de pausa, mantener el juego abierto si se cierra el runtime VR, invertir manos y crawl. [15][16][18]
- **Ajustes de servidor:** permitir/bloquear teletransporte, limitar World Scale, habilitar crawl, bloqueo físico con escudo, ataque mientras se bloquea, dual wielding, multiplicadores de headshot y precisión de proyectiles; los clientes 1.3.0+ aplican cambios y muestran avisos de configuración no estándar. [7][9][15][16][17]
- **Multiplayer:** para animaciones/poses VR completas se necesita servidor con mod/plugin (Spigot VSE, Forge VFE o servidor modded); en vanilla hay limitaciones descritas en la sección 1. [7]
- **Compatibilidad de mods:** Sodium e Iris soportados; OptiFine es opcional desde 1.0.0; otros mods pueden requerir actualizaciones cuando cambian internals de Vivecraft o entrar en conflicto con mixins/pantallas. [11][14][16]

## 11. Licencia y alcance clean-room

- **Licencia de Vivecraft:** el `LICENSE.md` de 1.17 atribuye el código Minecrift/Vivecraft a Pete Tabram y Mark Browning 2013 bajo **LGPL 3.0 or later**, confirmado por las cabeceras Java (`VRSettings.java`: «Licensed under the LGPL 3.0 or later»); el `LICENSE.md` de 26.3 dice «Vivecraft itself is licenced under LGPLv3» y Modrinth lo lista como LGPL-3.0-only; `crates/vr-vivecraft-options` usa el más permisivo de las fuentes portadas (LGPL-3.0-or-later). [13][14]
- **Minecraft no se incluye:** el código de Minecraft es de Mojang y está sujeto a su EULA; la licencia de Vivecraft no concede derechos sobre él. Otros componentes (JNA, LWJGL, NightConfig, etc.) tienen sus propias licencias. [13]
- **Uso de este informe:** es una especificación de comportamiento para diseño independiente. No contiene código, firmas, estructuras de datos ni detalles de implementación de Vivecraft; la única mención a un nombre de archivo/clase fuente (`VRSettings.java`, en la sección 11) sirve para citar la cabecera de licencia, no para describir su implementación. Cualquier implementación debe escribir su propio código a partir de estas reglas y de la especificación vanilla de Minecraft. (La excepción deliberada es `crates/vr-vivecraft-options`, un derivado/portado LGPL-3.0-or-later aislado y documentado en `PORTING-PLAN.md`, que no forma parte de este informe clean-room.)

## Fuentes consultadas

1. https://www.vivecraft.org/
2. https://www.vivecraft.org/downloads/
3. https://www.vivecraft.org/how-to-play/
4. https://www.vivecraft.org/faq/
5. https://www.vivecraft.org/vivecraft-steamvr-input/
6. https://www.vivecraft.org/mixed-reality-cam/
7. https://www.vivecraft.org/multiplayer/
8. https://www.vivecraft.org/update-for-oculus-touch/
9. https://www.vivecraft.org/vivecraft-1-16-1-and-new-features/
10. https://www.vivecraft.org/1-13-2-is-go-for-launch/
11. https://github.com/Vivecraft/VivecraftMod
12. https://github.com/Vivecraft/VivecraftMod/blob/Multiloader-26.3/README.md
13. https://github.com/Vivecraft/VivecraftMod/blob/Multiloader-26.3/LICENSE.md
14. https://modrinth.com/mod/vivecraft
15. https://github.com/Vivecraft/VivecraftMod/releases/tag/1.19.2-1.0.0
16. https://github.com/Vivecraft/VivecraftMod/releases/tag/1.21.1-1.2.0
17. https://github.com/Vivecraft/VivecraftMod/releases/tag/1.21.9-1.3.0
18. https://github.com/Vivecraft/VivecraftMod/releases/tag/26.3-1.3.19
19. https://github.com/Vivecraft/VivecraftMod/pull/481
20. https://github.com/Vivecraft/VivecraftMod/issues/413
21. https://github.com/Vivecraft/VivecraftMod/wiki

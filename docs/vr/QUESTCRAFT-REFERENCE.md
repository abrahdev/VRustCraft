# QuestCraft: referencia clean-room

> Informe en español, 18-dic-2026. Elaborado a partir de README, documentación, releases, issues, wiki y estructura pública de los repositorios; no reproduce código ni pretende ser una guía de implementación.

**Objeto de estudio.** QuestCraft (QCXR) es un port comunitario y no oficial de Minecraft: Java Edition que se ejecuta íntegramente en visores Android autónomos (Meta Quest 2/3 y Pico Neo 3/4/4U), sin PC ni streaming. Su última release oficial estable es **6.0.0** (31-may-2025). El repositorio principal solo contiene README, releases y enlaces; el código vive en **Pojlib** (núcleo Java) y **QCXR-XR-Wrapper** (lanzador Unity).[1][2][7][15][20]

## 1. Arquitectura y stack

- **Ejecución local:** el APK es una app Android que incorpora un runtime Java y ejecuta Minecraft Java, Fabric y mods en el SoC/GPU del visor. No hay renderizado remoto; la instalación inicial sí requiere internet.[1][16]
- **Capa de presentación (QCXR-XR-Wrapper):** proyecto Unity 2022.3 LTS (el README fija 2022.3.62f2) con Android Build Support. Aporta la escena VR del lanzador, UI, gestión de cuentas e instancias, Mod Manager, visor de logs y la sesión XR. Usa Unity OpenXR, XR Interaction Toolkit y el SDK OpenXR de PICO; el manifiesto pide `OPENXR_SYSTEM` y declara la actividad como app VR.[7][8][2]
- **Núcleo Java (Pojlib):** biblioteca Android (AAR) empaquetada dentro del wrapper, basada en PojavLauncher. Gestiona autenticación Microsoft, runtime OpenJDK multiarch actualizado, creación de instancias, descarga de cliente/librerías/assets de Mojang, Fabric, mods, argumentos de JVM y lanzamiento del juego; incluye puentes nativos para LWJGL, EGL, AWT, entrada y OpenXR.[6][7][10][13]
- **Contenido de juego:** el APK no trae Minecraft; Pojlib descarga el cliente, librerías y assets de la versión elegida. Las instancias son de **Fabric** y llevan como mods núcleo obligatorios **Fabric API** y un fork propio de **Vivecraft** con OpenXR (`VivecraftMod`), más mods de optimización por defecto. El antiguo mod **MCXR** (MIT) está archivado y fue reemplazado.[1][2][6][11][12]
- **Gráficos y audio:** LWJGL3 para Android con capa de compatibilidad LWJGLX (API LWJGL2) y **LightThinWrapper (LTW)** como traducción de OpenGL de escritorio a OpenGL ES; OpenAL para audio y cargador OpenXR para la sesión VR del juego. 6.0.0 cambió el renderer a LTW.[2][6][8]
- **Traspaso lanzador → juego:** el wrapper atenúa la pantalla y desinicializa su loader XR; Pojlib arranca la JVM dentro de la misma app y Vivecraft abre entonces su propia sesión OpenXR. Al salir de Minecraft se reinicia la actividad del lanzador.[9][10]

## 2. Arranque en el visor

- **Distribución:** APK desde GitHub Releases o SideQuest, instalado por sideload (SideQuest/ADB) tras activar desarrollador y orígenes desconocidos; no está publicado en la tienda oficial de Meta. En Quest aparece en «Unknown Sources».[1][16][20]
- **Primer arranque:** aceptar aviso legal/EULA; conceder permisos; iniciar sesión; elegir o crear instancia y pulsar Play. Si no existe la instancia de la versión elegida, se crea y comienza la descarga.[1][14]
- **Permisos:** el manifiesto declara micrófono (`RECORD_AUDIO`), internet, permiso OpenXR y vibración; 6.0.0 eliminó los permisos de almacenamiento. El micrófono es necesario para el chat de voz (Simple Voice Chat), aunque puede desactivarse en los ajustes del mod o al crear la instancia.[1][2][8][17]
- **Descarga y carga:** la primera vez por versión se descargan cliente, librerías, assets, Fabric y mods (el README estima ~10 min según conexión); después, cargar con mods por defecto tarda 1–4 min. Hay barra de progreso y visor de logs; conviene no quitarse el visor durante la descarga.[1][14]
- **Herramientas de 6.0.0:** comprobador/actualizador de assets, actualización automática del JRE, autocomprobación de Vivecraft para modo sentado, DNS alternativo, info legal y visor de logs. Si el juego falla, el lanzador se relanza al salir o reiniciar.[2][9]

## 3. Inicio de sesión y selección/importación de archivos

- **Flujo de autenticación:** OAuth 2.0 de tipo *device code* (MSAL) de Microsoft. El lanzador muestra un código corto y pide abrir `microsoft.com/link` en el navegador del visor, móvil u PC, iniciar sesión con la cuenta Microsoft propietaria de Java Edition y aprobar el acceso; después canjea el token contra Xbox Live/XSTS y los servicios de Minecraft para verificar titularidad y obtener perfil/piel.[10][14]
- **Cuentas:** tokens y cuentas se cachean localmente; 6.0.0 añadió multicuenta y un **modo demo** para cuentas sin Java Edition. El README sigue exigiendo una copia legal de Java Edition para jugar. El acceso requiere una cuenta Microsoft con titularidad de Java Edition (migrada si era Mojang) y puede fallar por controles parentales o cuentas infantiles.[1][2][10][17]
- **Fricciones históricas:** en 5.0.0, denegar el micrófono impedía llegar al login; se corrigió para no iniciar la captura si falta el permiso. También hubo fallos de autenticación por cortes de Microsoft o cuentas menores de edad.[17]
- **Selección de archivos:** el wrapper público (rama `master`) no declara permisos de almacenamiento ni usa un selector SAF general; trabaja en el directorio externo propio de la app (`/sdcard/Android/data/com.qcxr.qcxr/files`), accesible sin permiso de almacenamiento clásico.[8][9][10]
- **Mundos:** el botón de importar saves descomprime archivos dejados en `files/import-saves`; no abre un selector del sistema. **Mods manuales:** se copian a `files/instances/<instancia>/mods` por ADB/gestor de archivos, pero no aparecen en la lista del lanzador ni se actualizan desde él.[9][17]
- **Modpacks/archivos locales:** el Mod Manager busca y descarga desde Modrinth; la petición de importar un `.mrpack` local (#619) se cerró como «Ready in dev» en mayo-2025, pero el flujo público de 6.0.0 sigue centrado en Modrinth y no muestra selector local de paquetes.[2][9][17]

## 4. Instancias y carga de mods

- **Modelo de instancias:** cada instancia tiene nombre, versión de Minecraft, cargador Fabric, mods y configuración. 5.0.0 introdujo instancias personalizadas, soporte de modpacks y resource packs; 6.0.0 renovó la lista de mods automática y las configs preinstaladas.[3][5]
- **Versiones soportadas:** las notas de 6.0.0 dicen «hasta 1.21.4»; el README actual añade 1.21.5, y el `supportedVersions.json` de la rama 6.0.0 incluye 1.19.2, 1.19.4, 1.20.1, 1.20.4, 1.20.6, 1.21.1, 1.21.4 y 1.21.5. Cada versión se descarga por separado.[1][2][11]
- **Mods núcleo y por defecto:** Vivecraft y Fabric API son obligatorios y no se pueden desactivar; los mods preinstalados (Sodium, Lithium, FerriteCore, ModernFix, ImmediatelyFast, EntityCulling, MoreCulling, Krypton, BadOptimizations, etc., según versión) sí se pueden alternar. Simple Voice Chat figura entre los mods por defecto.[1][11]
- **Mod Manager:** permite buscar en Modrinth, instalar/desinstalar mods, resource packs y modpacks por instancia, resolver dependencias y crear una instancia nueva al instalar un `.mrpack` de Modrinth. No hay soporte documentado de Forge/NeoForge; el ecosistema es Fabric.[1][3][9]
- **Límites de mods:** los jars copiados a mano funcionan pero no se listan/actualizan en la UI (#737); las actualizaciones de modpacks pueden mostrar estado incorrecto (#736). Mods con requisitos de Java distintos al runtime fijado fallan (#751); no hay selector de JDK por instancia (#753, #786).[17][18]

## 5. Render VR/OpenXR

- **OpenXR nativo en ambas etapas:** 4.0.1 pasó el lanzador a OpenXR puro; 6.0.0 pasó Vivecraft a OpenXR y sustituyó MCXR por VivecraftMod. El wrapper integra el SDK OpenXR de PICO para Neo 3/4/4U y OpenXR de Unity para Quest; no requiere SteamVR ni PC.[2][4][7][8][12][15]
- **Renderer:** Minecraft Java espera OpenGL de escritorio; LTW traduce esas llamadas a OpenGL ES sobre el driver móvil. En 6.0.0 LTW es el renderer oficial; no hay renderer Vulkan oficial ni selector de runtime/renderer en la UI, solo peticiones abiertas (#753).[2][6][18]
- **Estéreo y sesión:** el estéreo lo gestiona Vivecraft sobre OpenXR (ajustes VR, incluida resolución de render estéreo). El wrapper cede la sesión XR al juego y la recupera al salir. El cierre por controladores dormidos (`InvalidHandle`, #596) figura como corregido en 6.0.0.[2][9][18]

## 6. UI y teclado

- **Lanzador:** UI renderizada en una escena Unity VR (entorno «Cozy Cabin» en 4.0.0, entorno y UI renovados en 5.0.0 y actualizados en 6.0.0), con menús espaciales apuntados por controlador, gestor de instancias, Mod Manager, ajustes, visor de logs y botones sociales.[2][3][5]
- **En juego:** la UI es la de Minecraft Java más la capa VR de Vivecraft: HUD/hotbar, inventario y menú radial para acciones; el teclado virtual se invoca desde el menú radial para chat, comandos o búsquedas.[1][19]
- **Teclado:** el teclado propio del lanzador falla al teclear rápido (#710); el teclado virtual de Vivecraft no responde en menús de Minecraft (#762, atribuido a Vivecraft). El soporte de teclado físico/HID externo está pedido (#597, #715) y no forma parte de 6.0.0.[19]
- **Voz:** Simple Voice Chat viene incluido y usa el micrófono; sin permiso se omite la captura. Puede desactivarse en los ajustes del mod.[2][11][17]

## 7. Mandos

- **Mapeo por defecto del README:** stick izquierdo mueve (pulsar = esprintar); stick derecho gira (pulsar = agacharse); gatillo izquierdo usar/colocar; gatillo derecho romper/agarrar; grip izquierdo/derecho desplaza la hotbar; X inventario; Y teletransporte; A menú radial; B saltar; botón Menú pausa/Esc; botón Meta vuelve a Home.[1]
- **Modos Vivecraft:** soporte roomscale, manos y teletransporte; existe modo sentado (con reparación automática de su config en 6.0.0) y modo zurdo, pero este último está reportado como roto en 6.0.0 (#707).[2][19]
- **Remapeo:** no hay menú de reasignación de mandos en el visor; en PC Vivecraft depende de SteamVR. QuestCraft marca «Rebindable controls» como planeado/en progreso (#627), y el error de «abrir controles de SteamVR» ya se reportó en 3.0.0 (#415).[19]
- **Otros límites:** el crash con controladores dormidos se corrigió en 6.0.0 (#596), pero siguen reportes de ausencia total de controles (#783). Full-body tracking (SlimeVR/OSC/cámaras) no está soportado oficialmente y la calibración falla (#741). Ratón/teclado externo siguen pendientes.[18][19]

## 8. Rendimiento

- **Factores:** hardware del visor (Quest 2 frente a Quest 3/Pico), distancia de render, complejidad del mundo, mods y memoria. Los mods de optimización y la asignación dinámica de RAM de 6.0.0 (con opción manual; el cálculo automático parte de la memoria disponible) buscan mitigar las limitaciones móviles.[1][2][10][11]
- **Cifras oficiales:** 5.0.0 anunció mejoras de rendimiento («90 to 120») y soporte Quest 3, pero sin metodología pública; deben leerse como objetivo y no como fps garantizados. 6.0.0 reporta mejoras y reduce el APK de ~100 MB a ~50 MB.[2][3][15]
- **Ajustes recomendados por el README:** en VR Settings > Stereo Rendering bajar la resolución (no la de cámara) al 80%; distancia de render 4–6; evitar 9 o más; mundos ligeros tipo Skyblock/Oneblock rinden mejor.[1][16]
- **Límites de contenido:** shaders y modpacks pesados no están garantizados; 4.0.0 dejaba fuera de su soporte completo a Distant Horizons e Immersive Portals y advertía de incompatibilidades de mods.[5]

## 9. Limitaciones conocidas y estado público

- **No oficial y sideload:** fuera de tiendas oficiales; el equipo avisa de que `questcraft.net` no es suyo y puede alojar malware; las fuentes oficiales son GitHub, SideQuest y `questcraft.org`.[1][20]
- **Compatibilidad:** techo de versiones 1.19.2–1.21.x (con la discrepancia 1.21.4/1.21.5 ya señalada), solo Fabric, mods sensibles a versión/runtime y soporte incompleto para algunos mods grandes.[2][5][11][18]
- **Archivos y runtime:** sin selector SAF general en el wrapper público; acceso manual a `Android/data/com.qcxr.qcxr/files` sujeto a restricciones de Android; mods manuales invisibles en UI; sin selector de JDK/runtime por instancia.[8][9][17][18]
- **Estado de issues (dic-2026):** abiertos o recientes: sin controles (#783), piel rota en 6.0.0 (#785), modo zurdo roto (#707), calibración FBT (#741), teclado en menús (#762), teclado del lanzador (#710), lista de mods manuales (#737), estado de modpacks (#736), selector de runtime (#753) y cambio de versión Java (#786). Hubo pantallas negras/cargas infinitas por descargas incompletas (#538, corregido en 2023).[17][18][19]
- **Calidad de fuentes:** la documentación de desarrollo está incompleta (páginas con texto de plantilla) y hay contradicciones entre README, JSON de versiones y notas de release; conviene contrastar siempre con el código y los issues.[11][13]

## 10. Licencia y aspectos legales

- **Titularidad del código:** el repo QuestCraft no contiene fuentes. **Pojlib** declara LGPL-3.0 y su archivo `LICENSE` es LGPLv3. **QCXR-XR-Wrapper** tiene archivo `LICENSE` y metadatos de GitHub LGPL-3.0, pero su README muestra badge/texto «GPLv3»: contradicción que debe aclararse antes de reutilizar.[6][7]
- **Antecedentes:** el fork antiguo de PojavLauncher para Quest está archivado y es GPL-3.0; MCXR está archivado bajo MIT.[12]
- **Componentes de terceros:** Pojlib lista PojavLauncher (LGPLv3), **LightThinWrapper** (PolyForm Shield, licencia source-available con cláusula de retirada en forks que la incumplan), OpenJDK (GPLv2), LWJGL3 (BSD-3), LWJGLX (licencia desconocida), Mesa y libepoxy (MIT), bhook (MIT), pro-grade y librerías Android (Apache-2.0). El APK combina además Unity/OpenXR/PICO con sus propias licencias.[6][7]
- **Minecraft:** Java Edition y sus assets son propiedad de Mojang/Microsoft; el README exige copia legal y el lanzador los descarga en tiempo de ejecución. El proyecto es un port comunitario no oficial; este informe no copia código ni recursos del juego.[1][16][20]

## Referencias

[1] README de QuestCraft: https://github.com/QuestCraftPlusPlus/QuestCraft
[2] Release 6.0.0: https://github.com/QuestCraftPlusPlus/QuestCraft/releases/tag/6.0.0
[3] Release 5.0.0: https://github.com/QuestCraftPlusPlus/QuestCraft/releases/tag/5.0.0
[4] Release 4.0.1: https://github.com/QuestCraftPlusPlus/QuestCraft/releases/tag/4.0.1
[5] Release 4.0.0: https://github.com/QuestCraftPlusPlus/QuestCraft/releases/tag/4.0.0
[6] Pojlib (README, licencia y componentes): https://github.com/QuestCraftPlusPlus/Pojlib
[7] QCXR-XR-Wrapper (README y licencia): https://github.com/QuestCraftPlusPlus/QCXR-XR-Wrapper
[8] Manifiesto Android y paquetes Unity: https://github.com/QuestCraftPlusPlus/QCXR-XR-Wrapper/blob/master/Assets/Plugins/Android/AndroidManifest.xml ; https://github.com/QuestCraftPlusPlus/QCXR-XR-Wrapper/blob/master/Packages/manifest.json
[9] Flujos públicos del wrapper (lanzamiento, importación, Mod Manager): https://github.com/QuestCraftPlusPlus/QCXR-XR-Wrapper/blob/master/Assets/Scripts/InstanceButton.cs ; https://github.com/QuestCraftPlusPlus/QCXR-XR-Wrapper/blob/master/Assets/Scripts/ModManager.cs
[10] Pojlib 6.0.0 (login, rutas, lanzamiento JVM): https://github.com/QuestCraftPlusPlus/Pojlib/blob/QuestCraft-6.0.0/src/main/java/pojlib/account/LoginHelper.java ; https://github.com/QuestCraftPlusPlus/Pojlib/blob/QuestCraft-6.0.0/src/main/java/pojlib/util/Constants.java ; https://github.com/QuestCraftPlusPlus/Pojlib/blob/QuestCraft-6.0.0/src/main/java/pojlib/util/JREUtils.java
[11] Versiones y mods de Pojlib 6.0.0: https://github.com/QuestCraftPlusPlus/Pojlib/blob/QuestCraft-6.0.0/supportedVersions.json ; https://github.com/QuestCraftPlusPlus/Pojlib/blob/QuestCraft-6.0.0/mods.json
[12] PojavLauncher Quest archivado y MCXR archivado: https://github.com/QuestCraftPlusPlus/PojavLauncher ; https://github.com/QuestCraftPlusPlus/MCXR
[13] Documentación de desarrollo: https://docs.questcraft.org/getting-started/introduction/ ; https://docs.questcraft.org/getting-started/setup/
[14] Guía de SideQuest (login y flujo de uso): https://medium.com/sidequestvr/how-to-play-minecraft-on-your-quest-3-with-questcraft-43312ecb1554
[15] Cobertura de UploadVR sobre 6.0.0: https://www.uploadvr.com/questcraft-6-0-release-pico-support/
[16] Minecraft Wiki, tutorial de Minecraft en VR: https://minecraft.wiki/w/Tutorial:Minecraft_in_VR
[17] Issues de autenticación, archivos y modpacks: https://github.com/QuestCraftPlusPlus/QuestCraft/issues/592 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/563 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/259 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/297 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/765 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/737 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/736 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/619
[18] Issues de runtime, render y estabilidad: https://github.com/QuestCraftPlusPlus/QuestCraft/issues/753 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/786 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/751 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/741 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/596 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/538 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/783 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/785
[19] Issues de UI, teclado y mandos: https://github.com/QuestCraftPlusPlus/QuestCraft/issues/627 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/415 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/707 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/762 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/710 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/597 ; https://github.com/QuestCraftPlusPlus/QuestCraft/issues/715
[20] Sitio oficial y ficha de SideQuest: https://questcraft.org/ ; https://sidequestvr.com/app/7150/questcraft

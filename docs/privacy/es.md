# Política de privacidad de Hamsooni Zip

Esta política se aplica a Hamsooni Zip.

Última modificación: 2026-11-27. Esta política se mantiene en el repositorio oficial de GitHub como `PRIVACY.md`. Los demás idiomas están en `docs/privacy/`.

## Resumen en una línea

Hamsooni Zip no recopila información personal.

No envía información por Internet.

Crear y extraer archivos ocurre solo en este PC.

## Recopilación y envío

Hamsooni Zip no crea cuentas.

No recopila nombres, direcciones de correo, ubicación ni identificadores de publicidad.

No envía registros de uso a un servidor externo.

No se conecta para buscar actualizaciones.

A fecha de 2026-11-27, esta aplicación no tiene ninguna función que envíe solicitudes por Internet. Los avisos sobre carpetas en la nube solo miran la ruta y los atributos del archivo. No usan la red.

## Archivos que permanecen solo en este PC

Las contraseñas no se guardan en Configuración.

Los ajustes que elija permanecen solo en este PC.

Las ubicaciones predeterminadas son:

Si coloca un archivo `hamsooni-zip.portable` junto al exe, la configuración se guarda junto al exe como `hamsooni-zip.settings`.

- Ajustes: `%LOCALAPPDATA%\HamsooniZip\settings.txt`
- Lista de programaciones: `schedules.txt` en la misma carpeta
- Registro de ejecución: `schedule-log.txt` en la misma carpeta
- Si la contraseña de la copia de seguridad programada está activada: `sched-pw-<número>.bin` en la misma carpeta (la contraseña se guarda bloqueada con la protección de datos de Windows (DPAPI), de modo que solo este usuario de Windows en este PC puede desbloquearla. Se borra al eliminar la programación o al desactivar la contraseña)
- Si el bloqueo de ajustes está activado: `settings-lock.txt` en la misma carpeta (solo un hash y una sal, no la contraseña) y `settings-lock.fail`
- Carpeta temporal: `%LOCALAPPDATA%\HamsooniZip\tmp` (se limpia al terminar un trabajo o en el siguiente inicio)
- Registros de bloqueo: `%LOCALAPPDATA%\HamsooniZip\crash` (no se crean en el uso normal; como máximo 5 archivos)

Si activa la compresión programada, se registra una tarea de usuario en el Programador de tareas de Windows. Al borrar la programación o desinstalar la aplicación, esa tarea también debería eliminarse.

Si usa copias programadas, de forma predeterminada se incluye dentro del archivo de copia un archivo de texto de registro (`_햄순이zip 백업 기록.txt`). El registro puede contener la hora de la copia, el nombre de la programación, los nombres de archivo como rutas relativas a la carpeta copiada y el resultado de cada uno; no incluye su nombre de usuario ni el nombre del PC. El registro se guarda solo en su dispositivo o en la ubicación que usted eligió, y el editor no lo recibe ni lo recopila. El registro de programaciones de este PC (`schedule-log.txt`) guarda solo cantidades y resultados, sin nombres de archivo. Puede desactivar esta función en cada programación.

Si usa la reparación de ZIP, puede aparecer una carpeta `Hamsooni Zip recovered` en Documentos solo cuando hay archivos reparados. Esa carpeta puede permanecer tras desinstalar la aplicación.

Los archivos que cree o extraiga están en las ubicaciones que elija. La aplicación no los envía al exterior.

El archivo de ajustes guarda valores como el tema, el idioma, el modo (Fácil, Normal, Detallado) y las opciones de pantalla. Si añadió carpetas de guardado favoritas, esas rutas también se guardan. El registro de programaciones puede conservar resultados y rutas. Estos archivos permanecen solo en este PC.

## ZIP con índice e índice programado (opcional)

Solo si elige un ZIP con índice, o activa la inclusión del índice en una copia de seguridad programada, el archivo comprimido puede incluir un archivo de índice (`AI_INDEX.json` y similares). El índice puede contener rutas relativas dentro del archivo, tamaños, tipos y notas que usted escribió, y según los ajustes puede incluir la fecha de modificación y parte de un valor de comprobación. El índice se guarda solo dentro del archivo que usted creó, y el editor no lo recibe ni lo recopila. Si elige hacer público el índice, el índice y las notas se pueden leer aunque no se conozca la contraseña. Si sube el archivo comprimido o el índice a un servicio de IA o de la nube, ese contenido puede enviarse a ese servicio; la aplicación no lo sube en su lugar.

## Registros de bloqueo

Un registro de bloqueo se escribe solo cuando el programa se detiene de forma inesperada, o cuando usted elige guardar información de diagnóstico.

El registro incluye valores para encontrar la causa, como la versión de la aplicación, un identificador de confirmación, la versión de Windows, el tamaño de la memoria, el nombre del procesador, el número de núcleos y el tipo de trabajo.

Las rutas de archivo se ocultan. No se incluyen contraseñas.

La aplicación no envía estos registros por Internet. Permanecen en este PC, a menos que copie el archivo usted mismo.

## Análisis de malware (opcional)

Solo cuando active esta función, el contenido de un archivo se muestra a la interfaz antivirus ya instalada en este PC (Windows AMSI).

Los archivos no se extraen primero al disco.

Hamsooni Zip no envía ese contenido por Internet.

Lo que haga el antivirus según sus propias reglas sigue la guía de ese producto.

## Menores

Esta aplicación no está pensada solo para niños.

No pregunta la edad, no crea cuentas infantiles ni recopila ubicación ni contactos.

## Contacto

Contacto: correo wholog.kr@gmail.com

Nombre del editor: Wholog

## Cambios

Si esta política cambia, se actualiza la fecha de este documento.

No hay un diseño actual para añadir funciones de red. Si se hace un cambio de ese tipo, esta política se actualizará primero.

La próxima versión trae las fechas a Script: momentos, duraciones y pasos de calendario, también en tablas, CSV y gráficas.

*The next version brings dates to Script: moments, durations and calendar steps, in tables, CSV files and plots too.*

## Español

### Novedades

- **Fechas y duraciones:** `datetime`, `duration` y las duraciones de calendario. `datetime(2024,1,31) + calmonths(1)` es el 29 de febrero.
- **Cuentas con fechas:** resta, ordena y compara; saca el año, la semana o el día del año; redondea con `dateshift` y mide con `between`.
- **Texto:** lee y escribe fechas con el formato que quieras (`uuuu-MM-dd HH:mm:ss`).
- **Tablas y CSV:** las fechas van en columnas y vuelven del archivo sin perder nada.
- **Gráficas:** los ejes muestran fechas y duraciones, y `datetick` convierte los números de serie.

### Correcciones

- `histcounts` con un borde `NaN` y `datevec(1e308)` cerraban el programa o no terminaban nunca. Ahora dan un error.

### Notas

- El panel de variables lo dibuja ya el núcleo de interfaz propio de Nodalia. Se ve igual; con `ABACO_OWN_PANELS=0` vuelve el anterior.
- No hay zonas horarias ni `timetable`. Un `.mat` no guarda fechas, y `save` te avisa; `.abd` sí.

## English

### New

- **Dates and durations:** `datetime`, `duration` and calendar durations. `datetime(2024,1,31) + calmonths(1)` is 29 February.
- **Arithmetic:** subtract, sort and compare; take the year, week or day of the year; round with `dateshift` and measure with `between`.
- **Text:** read and write dates in the format you choose (`uuuu-MM-dd HH:mm:ss`).
- **Tables and CSV:** dates go in columns and come back from the file without loss.
- **Plots:** axes show dates and durations, and `datetick` turns serial numbers into dates.

### Fixes

- `histcounts` with a `NaN` edge and `datevec(1e308)` ended the program or never finished. They are now errors.

### Notes

- The variables panel is now drawn by Nodalia's own interface core. It looks the same; `ABACO_OWN_PANELS=0` brings the old one back.
- There are no time zones and no `timetable`. A `.mat` file does not keep dates, and `save` warns you; `.abd` does.

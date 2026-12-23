La próxima versión trae las fechas a Script: momentos, duraciones y pasos de calendario, también en tablas, CSV y gráficas.

*The next version brings dates to Script: moments, durations and calendar steps, in tables, CSV files and plots too.*

## Español

### Novedades

- **Miniaturas en los archivos recientes:** Inicio muestra el diagrama, o las primeras líneas del documento, script o cuaderno. Se desactivan en Preferencias > Archivos.
- **Fechas y duraciones:** `datetime`, `duration` y las duraciones de calendario. `datetime(2024,1,31) + calmonths(1)` es el 29 de febrero.
- **Cuentas con fechas:** resta, ordena y compara; saca el año, la semana o el día del año; redondea con `dateshift` y mide con `between`.
- **Texto:** lee y escribe fechas con el formato que quieras (`uuuu-MM-dd HH:mm:ss`).
- **Tablas y CSV:** las fechas van en columnas y vuelven del archivo sin perder nada.
- **Gráficas:** los ejes muestran fechas y duraciones, y `datetick` convierte los números de serie.

### Correcciones

- `histcounts` con un borde `NaN` y `datevec(1e308)` cerraban el programa o no terminaban nunca. Ahora dan un error.

### Notas

- No hay zonas horarias ni `timetable`. Un `.mat` no guarda fechas, y `save` te avisa; `.abd` sí.

## English

### New

- **Pictures in the recent files:** Home shows the block diagram, or the first lines of the document, script or notebook. Preferences > Files turns them off.
- **Dates and durations:** `datetime`, `duration` and calendar durations. `datetime(2024,1,31) + calmonths(1)` is 29 February.
- **Arithmetic:** subtract, sort and compare; take the year, week or day of the year; round with `dateshift` and measure with `between`.
- **Text:** read and write dates in the format you choose (`uuuu-MM-dd HH:mm:ss`).
- **Tables and CSV:** dates go in columns and come back from the file without loss.
- **Plots:** axes show dates and durations, and `datetick` turns serial numbers into dates.

### Fixes

- `histcounts` with a `NaN` edge and `datevec(1e308)` ended the program or never finished. They are now errors.

### Notes

- There are no time zones and no `timetable`. A `.mat` file does not keep dates, and `save` warns you; `.abd` does.

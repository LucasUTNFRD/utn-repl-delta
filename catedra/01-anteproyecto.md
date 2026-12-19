# REPL-Delta. Anteproyecto de trabajo final

**Avance 1 · 19 de diciembre de 2026 · Borrador para la cátedra**

## Problema

En una comisión de 50 a 150 estudiantes, muchas entregas pueden coincidir con el cierre de un parcial. Si cada estudiante tiene que esperar la compilación, la ejecución de las pruebas y la respuesta del campus para obtener un comprobante, una demora del corrector puede dejarlo sin constancia de entrega.

El caso de estudio es el [Campus Virtual Global de la Facultad Regional Delta de la UTN](https://frd.cvg.utn.edu.ar/). El relevamiento público permite identificar Moodle como plataforma. Queda pendiente confirmar la versión, los permisos de integración y los recursos disponibles para una prueba institucional.

## Pregunta de investigación

¿Con qué recursos de cómputo puede un corrector autohospedado registrar las entregas de una comisión de hasta 150 estudiantes, conservar todos los intentos y actualizar la mejor nota en Moodle durante un parcial?

## Objetivo general

Diseñar y evaluar un prototipo de código abierto que integre edición, entrega y corrección automática de ejercicios de programación con Moodle mediante LTI 1.3.

## Objetivos específicos

1. Permitir que cada estudiante lea la consigna, escriba su solución y ejecute pruebas visibles sin usar Git.
2. Registrar cada intento antes de emitir su comprobante. Recuperar el mismo comprobante cuando se pierde la respuesta.
3. Ejecutar pruebas ocultas en un entorno aislado con versiones fijadas de Python, C, C++, Haskell, Prolog y Lean 4.
4. Comunicar a Moodle la primera calificación y cada mejora, incluso durante el examen. Conservar los intentos de menor puntaje.
5. Verificar los protocolos de concurrencia en TLA+ y contrastar sus trazas con pruebas de implementación.
6. Evaluar la modalidad supervisada con Safe Exam Browser en Windows y macOS, con el horario definido por el servidor.

## Método de evaluación

Se compararán ensayos con 50, 100 y 150 estudiantes simulados. Cada estudiante realizará dos entregas. La segunda se concentrará en los últimos diez segundos. Se repetirá el ensayo con el corrector detenido y con distintos límites de ejecución simultánea.

Se medirán el tiempo hasta recibir el comprobante, el consumo de memoria, la respuesta del editor, la demora de corrección y la actualización del libro de calificaciones. Se contrastarán los archivos recibidos y las notas con un conjunto de referencia. Como meta inicial, el 95 % de los comprobantes debería llegar en un segundo o menos. Cualquier entrega confirmada que se pierda invalida el ensayo.

Por separado, se probarán equipos de laboratorio de 2019 y equipos de estudiantes de bajos recursos. Las pruebas de carga se harán en un entorno controlado. La validación en el campus requiere un curso de prueba autorizado.

## Estado del avance

Se completó el relevamiento inicial de [alternativas tecnológicas](../doc/stack.md) y de la [integración con Moodle y SEB](../doc/moodle-seb.md). Se analizaron casos simulados de reintentos y resultados fuera de orden. Todavía no hay mediciones del laboratorio, verificación con TLC ni pruebas de integración con el campus.

Para los próximos avances se propone presentar las trazas del [modelo de concurrencia](../doc/concurrency.md), una demostración con Python y el informe de [capacidad](../doc/evaluation.md) para los seis lenguajes. La cátedra deberá confirmar el formato de las entregas y si los ejercicios de Prolog y Lean 4 requieren consultas y demostraciones formales, respectivamente.

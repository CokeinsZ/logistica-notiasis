//! El limitador de las peticiones a Dropi (ADR 0006, DRO-13), compartido por todos los carriles del worker:
//!
//! - por cuenta, las reglas de [`LimiteDeCuenta`]: nunca más de 30 en cualquier ventana de 60 s, se detiene si
//!   Dropi dice que quedan 20 o menos, y respeta `Retry-After` y los 429;
//! - global, un tope de respaldo para todas las cuentas juntas (`NOTIASIS_DROPI_PETICIONES_POR_MINUTO`), por si el
//!   límite de Dropi fuera por IP. Se reparte por turnos: las cuentas esperan en una fila (el `Mutex` de tokio
//!   atiende en orden de llegada), así una cuenta con mucho trabajo no deja sin turno a las demás.
//!
//! Vive en la memoria del worker: por eso corre una sola réplica del worker, y al arrancar una cuenta que pidió
//! hace menos de una ventana espera a que pase ([`Limitador::bloquear_hasta`]).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::dominio::limite::{LimiteDeCuenta, MINIMO_RESTANTE, POR_CUENTA, Senales, VENTANA, Ventana};

/// Los topes. En producción, los del ADR 0006; las pruebas usan ventanas cortas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Topes {
    pub por_cuenta: usize,
    pub global: usize,
    pub ventana: Duration,
    pub minimo_restante: u32,
}

impl Topes {
    /// Los del ADR 0006, con el tope global configurado.
    pub fn de_produccion(global: usize) -> Self {
        Self {
            por_cuenta: POR_CUENTA,
            global,
            ventana: VENTANA,
            minimo_restante: MINIMO_RESTANTE,
        }
    }
}

#[derive(Debug)]
pub struct Limitador {
    topes: Topes,
    global: tokio::sync::Mutex<Ventana>,
    cuentas: Mutex<HashMap<i64, LimiteDeCuenta>>,
}

impl Limitador {
    pub fn nuevo(topes: Topes) -> Self {
        Self {
            topes,
            global: tokio::sync::Mutex::new(Ventana::nueva(topes.global, topes.ventana)),
            cuentas: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn ventana(&self) -> Duration {
        self.topes.ventana
    }

    fn con_cuenta<T>(&self, cuenta: i64, f: impl FnOnce(&mut LimiteDeCuenta) -> T) -> T {
        // Un pánico con el candado tomado no deja el mapa a medias: cada operación es completa.
        let mut cuentas = self
            .cuentas
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let limite = cuentas.entry(cuenta).or_insert_with(|| {
            LimiteDeCuenta::nuevo(
                self.topes.por_cuenta,
                self.topes.ventana,
                self.topes.minimo_restante,
            )
        });
        f(limite)
    }

    /// Si la cuenta ya pidió algo desde que arrancó el worker.
    pub(crate) fn conocida(&self, cuenta: i64) -> bool {
        self.cuentas
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains_key(&cuenta)
    }

    pub(crate) fn bloquear_hasta(&self, cuenta: i64, hasta: Instant) {
        self.con_cuenta(cuenta, |l| l.bloquear_hasta(hasta));
    }

    /// Espera el turno de una petición de la cuenta. Devuelve si tuvo que esperar por algún límite.
    pub(crate) async fn turno(&self, cuenta: i64) -> bool {
        let mut espero = false;
        loop {
            // Lo de la cuenta se espera fuera de la fila global: no le quita el turno a las demás.
            let espera = self.con_cuenta(cuenta, |l| l.espera(Instant::now()));
            if !espera.is_zero() {
                espero = true;
                tokio::time::sleep(espera).await;
                continue;
            }
            let mut global = self.global.lock().await;
            let espera = global.espera(Instant::now());
            if !espera.is_zero() {
                espero = true;
                // Con la fila tomada: las que llegaron después esperan detrás.
                tokio::time::sleep(espera).await;
            }
            let ahora = Instant::now();
            let lista = self.con_cuenta(cuenta, |l| {
                let lista = l.espera(ahora).is_zero();
                if lista {
                    l.registrar_peticion(ahora);
                }
                lista
            });
            if lista {
                global.registrar(ahora);
                return espero;
            }
        }
    }

    /// Lo que dijo Dropi de su límite en la respuesta.
    /// DIN-03 · Cuántas peticiones puede hacer la cuenta ya, sin esperar, con su límite y el global: lo que usa el
    /// detalle, que nunca espera turno (lo que piden las personas va primero).
    pub(crate) async fn disponibles(&self, cuenta: i64) -> usize {
        let ahora = Instant::now();
        let de_la_cuenta = self.con_cuenta(cuenta, |l| l.disponibles(ahora));
        de_la_cuenta.min(self.global.lock().await.disponibles(ahora))
    }

    pub(crate) fn registrar_respuesta(&self, cuenta: i64, senales: Senales) {
        self.con_cuenta(cuenta, |l| l.registrar_respuesta(Instant::now(), senales));
    }
}

#[cfg(test)]
mod pruebas {
    use std::sync::Arc;

    use super::*;

    fn topes(por_cuenta: usize, global: usize, ventana_ms: u64) -> Topes {
        Topes {
            por_cuenta,
            global,
            ventana: Duration::from_millis(ventana_ms),
            minimo_restante: 20,
        }
    }

    /// Cuántas marcas caen en la peor ventana.
    fn maximo_en_ventana(marcas: &[Instant], ventana: Duration) -> usize {
        let mut marcas = marcas.to_vec();
        marcas.sort();
        (0..marcas.len())
            .map(|i| {
                marcas[i..]
                    .iter()
                    .take_while(|m| m.duration_since(marcas[i]) < ventana)
                    .count()
            })
            .max()
            .unwrap_or(0)
    }

    #[tokio::test]
    async fn tres_cuentas_a_la_vez_no_pasan_el_tope_global_y_se_turnan() {
        let limitador = Arc::new(Limitador::nuevo(topes(5, 6, 300)));
        let inicio = Instant::now();
        let mut tareas = Vec::new();
        for cuenta in 1..=3 {
            let limitador = limitador.clone();
            tareas.push(tokio::spawn(async move {
                let mut marcas = Vec::new();
                for _ in 0..8 {
                    limitador.turno(cuenta).await;
                    marcas.push(Instant::now());
                }
                marcas
            }));
        }
        let mut todas = Vec::new();
        for tarea in tareas {
            let marcas = tarea.await.unwrap();
            assert!(
                maximo_en_ventana(&marcas, Duration::from_millis(300)) <= 5,
                "tope por cuenta"
            );
            todas.push(marcas);
        }
        let juntas: Vec<Instant> = todas.concat();
        assert!(
            maximo_en_ventana(&juntas, Duration::from_millis(300)) <= 6,
            "tope global"
        );
        // Por turnos: ninguna termina mucho antes que las demás.
        let finales: Vec<Duration> = todas
            .iter()
            .map(|m| m[m.len() - 1].duration_since(inicio))
            .collect();
        let (min, max) = (finales.iter().min().unwrap(), finales.iter().max().unwrap());
        assert!(*max - *min < Duration::from_millis(400), "{finales:?}");
    }

    #[tokio::test]
    async fn un_429_detiene_solo_a_su_cuenta() {
        let limitador = Limitador::nuevo(topes(30, 30, 60_000));
        assert!(!limitador.conocida(1));
        assert!(!limitador.turno(1).await);
        assert!(limitador.conocida(1));
        limitador.registrar_respuesta(
            1,
            Senales {
                limitada: true,
                reintentar_en: Some(Duration::from_millis(200)),
                ..Senales::default()
            },
        );
        let antes = Instant::now();
        assert!(!limitador.turno(2).await, "la otra cuenta sigue");
        assert!(antes.elapsed() < Duration::from_millis(100));
        assert!(limitador.turno(1).await, "esperó el Retry-After");
        assert!(antes.elapsed() >= Duration::from_millis(200));
    }

    #[tokio::test]
    async fn al_arrancar_espera_lo_que_falta_de_la_ventana() {
        let limitador = Limitador::nuevo(topes(30, 30, 60_000));
        let antes = Instant::now();
        limitador.bloquear_hasta(7, antes + Duration::from_millis(150));
        assert!(limitador.turno(7).await);
        assert!(antes.elapsed() >= Duration::from_millis(150));
    }
}

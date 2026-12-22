//! NOV-01 · Las novedades de un pedido (fase 12, lo que se toma de Optimux): cada vez que entra en novedad, con su hora,
//! lo que reportó la transportadora y si se solucionó en el origen. Reglas puras: sin SQL.
//!
//! - **Del historial del pedido completo** (el exacto): cada vez que el pedido entra en un estado del grupo novedad
//!   empieza una; los estados de novedad seguidos son la misma, con el último texto que trajeron. Un estado que
//!   soluciona la novedad (en Dropi, «NOVEDAD SOLUCIONADA») le pone la hora de la solución a la última.
//! - **De la sincronización** (lo que se ve en las listas, mientras llega el exacto): la misma regla, con lo que se ve
//!   en cada vuelta (ver `infraestructura/novedades.rs`).
//!
//! El motivo sale del texto con las reglas de la empresa (`pedidos.motivo_de_novedad`): el primer motivo, por su orden,
//! que tenga alguna de sus palabras en el texto.

use jiff::Timestamp;

use super::Grupo;

/// Lo más largo que se guarda del texto de una novedad (como `pedidos.pedido.novedad`).
pub(crate) const LARGO_DEL_TEXTO: usize = 300;
/// Las palabras de un motivo: de 1 a 40, de 2 a 60 letras cada una.
pub(crate) const MAXIMO_DE_PALABRAS: usize = 40;

/// Una entrada del historial, con el grupo de su estado (el de la empresa).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entrada<'a> {
    pub(crate) grupo: Grupo,
    pub(crate) en: Timestamp,
    pub(crate) texto: Option<&'a str>,
    pub(crate) soluciona: bool,
}

/// Una novedad del pedido, lista para guardar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Novedad {
    pub(crate) ocurrida_en: Timestamp,
    pub(crate) texto: Option<String>,
    pub(crate) solucionada_en: Option<Timestamp>,
}

/// El texto que se guarda: sin espacios a los lados, vacío como ninguno y cortado a [`LARGO_DEL_TEXTO`].
pub(crate) fn texto_de_novedad(texto: Option<&str>) -> Option<String> {
    let t = texto?.trim();
    (!t.is_empty()).then(|| t.chars().take(LARGO_DEL_TEXTO).collect())
}

/// Las novedades de un pedido según su historial completo. `texto_actual`: el que trae el pedido ahora (Dropi deja el
/// de la última novedad); si la última llegó sin texto en el historial, se queda con ese.
pub(crate) fn del_historial(entradas: &[Entrada<'_>], texto_actual: Option<&str>) -> Vec<Novedad> {
    let mut ordenadas: Vec<&Entrada<'_>> = entradas.iter().collect();
    ordenadas.sort_by_key(|e| e.en);
    let mut novedades: Vec<Novedad> = Vec::new();
    let mut abierta = false;
    for e in ordenadas {
        if e.soluciona {
            if let Some(ultima) = novedades.last_mut()
                && ultima.solucionada_en.is_none()
            {
                ultima.solucionada_en = Some(e.en);
            }
            abierta = false;
        } else if e.grupo == Grupo::Novedad {
            let texto = texto_de_novedad(e.texto);
            match novedades.last_mut() {
                // La misma novedad: vale el último texto que llegó.
                Some(ultima) if abierta => {
                    if texto.is_some() {
                        ultima.texto = texto;
                    }
                }
                _ => {
                    novedades.push(Novedad {
                        ocurrida_en: e.en,
                        texto,
                        solucionada_en: None,
                    });
                    abierta = true;
                }
            }
        } else {
            abierta = false;
        }
    }
    if let Some(ultima) = novedades.last_mut()
        && ultima.texto.is_none()
    {
        ultima.texto = texto_de_novedad(texto_actual);
    }
    novedades
}

/// Un motivo de novedad como lo escribe un administrador, ya validado: el nombre sin espacios de más y las palabras
/// sin repetir (sin contar mayúsculas ni tildes), en el orden en que se escribieron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MotivoValido {
    pub(crate) nombre: String,
    pub(crate) palabras: Vec<String>,
}

/// Por qué no se acepta un motivo (el campo y el mensaje).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MotivoInvalido {
    pub(crate) campo: &'static str,
    pub(crate) mensaje: &'static str,
}

fn sin_espacios_de_mas(texto: &str) -> String {
    texto.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Como `nucleo.normalizar`, para no repetir palabras: minúsculas y sin tildes.
fn comparable(texto: &str) -> String {
    texto
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'Á' | 'À' | 'Ä' | 'Â' => 'a',
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'Ó' | 'Ò' | 'Ö' | 'Ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'u',
            'ñ' | 'Ñ' => 'n',
            otro => otro.to_lowercase().next().unwrap_or(otro),
        })
        .collect()
}

/// NOV-01 · Valida un motivo: nombre de 2 a 60 letras y de 1 a [`MAXIMO_DE_PALABRAS`] palabras o frases de 2 a 60
/// letras (las vacías se ignoran y las repetidas quedan una vez).
pub(crate) fn validar_motivo(nombre: &str, palabras: &[String]) -> Result<MotivoValido, MotivoInvalido> {
    let nombre = sin_espacios_de_mas(nombre);
    if !(2..=60).contains(&nombre.chars().count()) {
        return Err(MotivoInvalido {
            campo: "nombre",
            mensaje: "El nombre debe tener entre 2 y 60 letras.",
        });
    }
    let mut vistas = Vec::new();
    let mut limpias = Vec::new();
    for p in palabras {
        let p = sin_espacios_de_mas(p);
        if p.is_empty() {
            continue;
        }
        if !(2..=60).contains(&p.chars().count()) {
            return Err(MotivoInvalido {
                campo: "palabras",
                mensaje: "Cada palabra o frase debe tener entre 2 y 60 letras.",
            });
        }
        let clave = comparable(&p);
        if !vistas.contains(&clave) {
            vistas.push(clave);
            limpias.push(p);
        }
    }
    if limpias.is_empty() {
        return Err(MotivoInvalido {
            campo: "palabras",
            mensaje: "Escribe al menos una palabra o frase que traiga el texto de la novedad.",
        });
    }
    if limpias.len() > MAXIMO_DE_PALABRAS {
        return Err(MotivoInvalido {
            campo: "palabras",
            mensaje: "Un motivo puede tener hasta 40 palabras o frases.",
        });
    }
    Ok(MotivoValido {
        nombre,
        palabras: limpias,
    })
}

#[cfg(test)]
mod pruebas {
    use super::Grupo::{Devolucion, EnCamino, Entregado, PendienteConfirmacion};
    use super::*;

    fn a_las(hora: i8) -> Timestamp {
        jiff::tz::TimeZone::UTC
            .to_timestamp(jiff::civil::date(2026, 12, 10).at(hora, 0, 0, 0))
            .unwrap()
    }

    fn entrada(grupo: Grupo, hora: i8, texto: Option<&'static str>) -> Entrada<'static> {
        Entrada {
            grupo,
            en: a_las(hora),
            texto,
            soluciona: false,
        }
    }

    fn solucion(hora: i8) -> Entrada<'static> {
        Entrada {
            grupo: EnCamino,
            en: a_las(hora),
            texto: None,
            soluciona: true,
        }
    }

    #[test]
    fn cada_entrada_en_novedad_es_una_y_la_solucion_va_a_la_ultima() {
        let historial = [
            entrada(PendienteConfirmacion, 1, None),
            entrada(EnCamino, 2, None),
            entrada(Grupo::Novedad, 3, Some("No contesta Cliente")),
            solucion(4),
            entrada(EnCamino, 5, None),
            entrada(Grupo::Novedad, 6, Some("  Dirección incompleta ")),
            entrada(Devolucion, 8, None),
        ];
        assert_eq!(
            del_historial(&historial, Some("Dirección incompleta")),
            [
                Novedad {
                    ocurrida_en: a_las(3),
                    texto: Some("No contesta Cliente".into()),
                    solucionada_en: Some(a_las(4)),
                },
                Novedad {
                    ocurrida_en: a_las(6),
                    texto: Some("Dirección incompleta".into()),
                    solucionada_en: None,
                },
            ]
        );
    }

    #[test]
    fn estados_de_novedad_seguidos_son_la_misma_con_el_ultimo_texto() {
        let historial = [
            entrada(Grupo::Novedad, 3, None),
            entrada(Grupo::Novedad, 4, Some("No hay quien reciba")),
            entrada(Grupo::Novedad, 5, None),
        ];
        assert_eq!(
            del_historial(&historial, None),
            [Novedad {
                ocurrida_en: a_las(3),
                texto: Some("No hay quien reciba".into()),
                solucionada_en: None,
            }]
        );
    }

    #[test]
    fn la_ultima_sin_texto_toma_el_del_pedido_y_el_historial_se_ordena_por_hora() {
        let historial = [
            entrada(EnCamino, 9, None),
            entrada(Grupo::Novedad, 7, None),
            entrada(Grupo::Novedad, 2, None),
            entrada(EnCamino, 3, None),
        ];
        assert_eq!(
            del_historial(&historial, Some("Cita Previa")),
            [
                Novedad {
                    ocurrida_en: a_las(2),
                    texto: None,
                    solucionada_en: None,
                },
                Novedad {
                    ocurrida_en: a_las(7),
                    texto: Some("Cita Previa".into()),
                    solucionada_en: None,
                },
            ]
        );
    }

    #[test]
    fn una_solucion_sin_novedad_antes_no_hace_nada_y_no_se_soluciona_dos_veces() {
        assert!(del_historial(&[solucion(1), entrada(Entregado, 2, None)], Some("x")).is_empty());
        let historial = [entrada(Grupo::Novedad, 1, Some("a")), solucion(2), solucion(5)];
        assert_eq!(del_historial(&historial, None)[0].solucionada_en, Some(a_las(2)));
        // Si vuelve a la ruta sin pasar por «solucionada» y luego se soluciona, la solución es de esa novedad.
        let historial = [
            entrada(Grupo::Novedad, 1, Some("a")),
            entrada(EnCamino, 2, None),
            solucion(3),
        ];
        assert_eq!(del_historial(&historial, None)[0].solucionada_en, Some(a_las(3)));
    }

    #[test]
    fn el_texto_se_limpia_y_se_corta() {
        assert_eq!(texto_de_novedad(Some("   ")), None);
        assert_eq!(texto_de_novedad(None), None);
        let largo = "x".repeat(400);
        assert_eq!(
            texto_de_novedad(Some(&largo)).unwrap().chars().count(),
            LARGO_DEL_TEXTO
        );
    }

    #[test]
    fn un_motivo_valido_quita_espacios_vacias_y_repetidas() {
        let m = validar_motivo(
            "  No   contesta ",
            &[
                "no contesta".into(),
                " ".into(),
                "NO CONTESTÁ".into(),
                "apagado".into(),
            ],
        )
        .unwrap();
        assert_eq!(m.nombre, "No contesta");
        assert_eq!(m.palabras, ["no contesta", "apagado"]);
    }

    #[test]
    fn un_motivo_sin_nombre_o_sin_palabras_no_se_acepta() {
        assert_eq!(validar_motivo("x", &["ab".into()]).unwrap_err().campo, "nombre");
        assert_eq!(
            validar_motivo("Otro", &[" ".into()]).unwrap_err().campo,
            "palabras"
        );
        assert_eq!(
            validar_motivo("Otro", &["a".into()]).unwrap_err().campo,
            "palabras"
        );
        let muchas: Vec<String> = (0..41).map(|i| format!("palabra {i}")).collect();
        assert_eq!(validar_motivo("Otro", &muchas).unwrap_err().campo, "palabras");
    }
}

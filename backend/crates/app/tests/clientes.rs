//! CLI-01 · El cliente de cada empresa por su celular, con PostgreSQL real y el rol `notiasis_app`.

#![allow(clippy::unwrap_used)]

mod comun;

use std::collections::HashMap;

use comun::Entorno;
use nucleo::{Alcance, IdEmpresa, Telefono};
use plataforma::base_datos::UnidadDeTrabajo;

fn telefono(digitos: &str) -> Telefono {
    Telefono::guardado(digitos).unwrap()
}

async fn identificar(e: &Entorno, empresa: i64, clientes: &[(&str, &str)]) -> HashMap<Telefono, i64> {
    let empresa = IdEmpresa::nuevo(empresa);
    let mut c = UnidadDeTrabajo::iniciar(&e.base.app, Alcance::Sistema { empresa })
        .await
        .unwrap();
    let clientes: Vec<(Telefono, String)> = clientes
        .iter()
        .map(|(t, n)| (telefono(t), (*n).to_owned()))
        .collect();
    let ids = clientes::api::identificar(&mut c, empresa, &clientes)
        .await
        .unwrap();
    c.confirmar().await.unwrap();
    ids
}

async fn nombre(e: &Entorno, id: i64) -> Option<String> {
    sqlx::query_scalar("SELECT nombre FROM clientes.cliente WHERE id = $1")
        .bind(id)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap()
}

#[tokio::test]
async fn un_celular_es_un_cliente_de_cada_empresa_con_su_ultimo_nombre() {
    let e = Entorno::nuevo().await;
    let a = e
        .empresa_con_propietario("Tienda A", "ana")
        .await
        .empresa
        .unwrap();
    let b = e
        .empresa_con_propietario("Tienda B", "beto")
        .await
        .empresa
        .unwrap();

    let primera = identificar(&e, a, &[("573001112233", "Laura"), ("573004445566", "Pedro")]).await;
    assert_eq!(primera.len(), 2);
    let laura = primera[&telefono("573001112233")];

    // El mismo celular vuelve con otro nombre (dos veces en la misma página: gana el último).
    let segunda = identificar(
        &e,
        a,
        &[("573001112233", "Laura M"), ("573001112233", "Laura Martínez")],
    )
    .await;
    assert_eq!(segunda[&telefono("573001112233")], laura, "es el mismo cliente");
    assert_eq!(nombre(&e, laura).await.as_deref(), Some("Laura Martínez"));

    // En otra empresa, el mismo celular es otro cliente: los datos de una empresa no se cruzan.
    let de_b = identificar(&e, b, &[("573001112233", "")]).await;
    assert_ne!(de_b[&telefono("573001112233")], laura);
    assert_eq!(
        nombre(&e, de_b[&telefono("573001112233")]).await,
        None,
        "sin nombre queda vacío"
    );
    assert_eq!(
        nombre(&e, laura).await.as_deref(),
        Some("Laura Martínez"),
        "no toca al de A"
    );

    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM clientes.cliente")
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(total, 3);
    e.terminar().await;
}

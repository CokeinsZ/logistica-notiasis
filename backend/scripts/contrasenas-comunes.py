#!/usr/bin/env python3
"""Genera modulos/identidad/src/dominio/contrasenas-comunes.txt (ASVS 6.2.4).

Toma dos listas públicas de SecLists (licencia MIT, © Daniel Miessler), ordenadas de la contraseña más común a
la menos, y deja las que cumplen la regla de la plataforma (`ContrasenaNueva`): 6 a 128 caracteres, con una letra,
un número y un carácter especial (el espacio no cuenta). Van en minúsculas, sin repetir, intercaladas por su
puesto en cada lista y después de las propias de la plataforma. Si cambia la regla, cambie `cumple` y vuelva a
correrlo:

    python3 backend/scripts/contrasenas-comunes.py
"""

import pathlib
import urllib.request

LISTAS = [
    "https://raw.githubusercontent.com/danielmiessler/SecLists/master/Passwords/Common-Credentials/Pwdb_top-1000000.txt",
    "https://raw.githubusercontent.com/danielmiessler/SecLists/master/Passwords/Common-Credentials/xato-net-10-million-passwords-1000000.txt",
]

# Las de aquí, que no salen en las listas en inglés.
PROPIAS = [
    "contraseña1!", "contrasena1!", "colombia1!", "colombia.1", "colombia2026!", "dropi123!", "dropi.123",
    "hola123!", "hola.123", "admin.123", "admin@123", "admin123!", "abc.123", "abc-123", "abc@123", "a123456!",
    "123456a!", "123abc!", "password.1", "qwerty.1",
]

SALIDA = pathlib.Path(__file__).resolve().parent.parent / "modulos/identidad/src/dominio/contrasenas-comunes.txt"


def cumple(p: str) -> bool:
    if not 6 <= len(p) <= 128:
        return False
    letra = any(c.isalpha() for c in p)
    numero = any(c in "0123456789" for c in p)
    especial = any(not c.isalnum() and not c.isspace() for c in p)
    return letra and numero and especial


def de_la_lista(url: str) -> list[str]:
    with urllib.request.urlopen(url, timeout=120) as respuesta:
        texto = respuesta.read().decode("utf-8", errors="replace")
    return [p.lower() for p in texto.splitlines() if p and "�" not in p and cumple(p)]


def main() -> None:
    listas = [de_la_lista(url) for url in LISTAS]
    vistas: set[str] = set()
    salida: list[str] = []
    for p in PROPIAS + [p for fila in zip_largo(listas) for p in fila]:
        if cumple(p) and p not in vistas:
            vistas.add(p)
            salida.append(p)
    SALIDA.write_text("\n".join(salida) + "\n", encoding="utf-8")
    print(f"{len(salida)} contraseñas en {SALIDA}")


def zip_largo(listas: list[list[str]]):
    for i in range(max(map(len, listas))):
        yield [lista[i] for lista in listas if i < len(lista)]


if __name__ == "__main__":
    main()

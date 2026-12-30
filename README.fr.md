# Farline

Un client Windows léger et libre qui se connecte aux serveurs NordVPN en WireGuard (NordLynx), avec une carte sur laquelle on clique.

> **Client non officiel, sans lien avec Nord Security. NordVPN est une marque de Nord Security.**

[English](README.md)

## Ce qu'il fait

- Se connecte en un clic au meilleur serveur recommandé par NordVPN à cet instant : n'importe où, dans un pays, dans une ville, ou sur un serveur précis (`fr1282`).
- Une carte du monde : un clic sur une ville la choisit, un double-clic s'y connecte ou y bascule. Une liste des pays, avec drapeaux et filtre, fait de même.
- Kill switch activé par défaut : rien ne sort du PC hors du tunnel, IPv6 compris, même pendant un changement de serveur ou après un plantage du tunnel.
- DNS de Nord, ou un ou deux résolveurs publics de ton choix.
- Accès au réseau local en option (imprimantes, NAS, diffusion) pendant la connexion, le DNS restant dans le tunnel.
- Connexion au lancement (connexion rapide ou dernier lieu), lieu préféré pour la connexion rapide, notification à chaque connexion ou coupure, lieux virtuels masquables, raccourcis bureau et menu Démarrer modifiables à tout moment.
- Favoris, lieux récents, filtre P2P, démarrage avec Windows (réduit ou non), icône dans la zone de notification avec favoris, lieux récents et changement de serveur, thème clair, sombre ou celui du système, en français, anglais, allemand, espagnol, italien et portugais du Brésil (la langue de Windows par défaut).
- Mises à jour : l'app propose chaque nouvelle version avec ses changements et montre les nouveautés une fois à jour. Sous Windows, elle l'installe elle-même après avoir vérifié sa signature ; sous Linux, elle donne le lien du paquet. Désactivable.
- Aucune télémétrie. Les appels réseau vont à l'API NordVPN (liste des serveurs, recommandations, ta clé WireGuard, ton IP publique) et, sauf si tu désactives la vérification des mises à jour, à GitHub (le `latest.json` des releases de ce dépôt, puis l'installeur).

## Prérequis

- Windows 10 ou 11, x64, ou un Linux x64 avec systemd, noyau 5.6 ou plus récent et glibc 2.35 ou plus récente : Ubuntu 22.04, Debian 12, Fedora 36 et suivants.
- Un abonnement NordVPN actif et un **jeton d'accès**, créé dans Nord Account, rubrique NordVPN > [Jetons d'accès](https://my.nordaccount.com/dashboard/nordvpn/access-tokens/). L'app ouvre cette page pour toi.
- Les droits administrateur une seule fois, pour installer le service.

L'app officielle NordVPN n'est pas nécessaire. Elle peut rester installée : Farline refuse seulement de se connecter tant qu'elle est connectée, et n'y touche jamais.

## Installation sous Windows

1. Télécharge `Farline_<version>_x64-setup.exe` depuis la [dernière version](https://github.com/Kronys256/Farline/releases/latest).
2. Si tu veux, vérifie-le avec le fichier `SHA256SUMS` de la même version :

   ```powershell
   (Get-FileHash .\Farline_1.1.0_x64-setup.exe -Algorithm SHA256).Hash
   ```

3. Lance-le. Les binaires ne sont pas encore signés : Windows SmartScreen peut avertir d'un éditeur inconnu. Choisis **Informations complémentaires**, puis **Exécuter quand même**. Windows demande ensuite les droits administrateur, pour le service.
4. Clique sur **Ouvrir Nord Account**, génère un jeton d'accès et copie-le : Farline le récupère. Tu peux aussi le coller.

Le jeton est gardé dans le Gestionnaire d'identifiants de Windows, pour ton compte Windows seulement. Si tu choisis **Rester connecté**, ta clé WireGuard y est gardée aussi : l'app marche encore quand le jeton expire, et révoquer le jeton chez Nord ne suffit plus à couper ce PC ([détails, en anglais](SECURITY.md#the-token-and-the-key)). **Réglages > Oublier le jeton** efface les deux du PC. Le jeton reste valable chez Nord tant que tu ne le révoques pas dans Nord Account.

## Installation sous Linux

Télécharge le paquet depuis la [dernière version](https://github.com/Kronys256/Farline/releases/latest), puis :

```bash
sudo apt install ./Farline_1.1.0_amd64.deb        # Ubuntu, Debian, Mint
sudo dnf install ./Farline-1.1.0-1.x86_64.rpm     # Fedora
```

Le service démarre tout seul. Pour mettre à jour, c'est la même commande avec le nouveau paquet ; une connexion en cours y survit.

- Le jeton (et la clé) sont gardés dans le trousseau du système (GNOME Keyring ou KWallet), qui doit être installé et déverrouillé.
- Sous GNOME, l'icône de la zone de notification demande l'[extension AppIndicator](https://extensions.gnome.org/extension/615/appindicator-support/) (déjà présente sous Ubuntu). Sans elle, relance l'app pour retrouver sa fenêtre.
- Avec le kill switch, les conteneurs et machines virtuelles passent par le tunnel. Pour les joindre depuis le PC, active **Accès au réseau local**.

## Désinstallation

**Linux** : `sudo apt remove farline` ou `sudo dnf remove farline`. Cela retire le tunnel, les règles de pare-feu, les réglages DNS et les données du service. Utilise d'abord **Oublier le jeton** pour l'effacer du trousseau.

**Windows** : Paramètres Windows > Applications > Farline > Désinstaller. Cela retire le service, l'adaptateur réseau, les règles de pare-feu et les données du service. Pour effacer aussi le jeton, utilise d'abord **Oublier le jeton**, ou supprime les entrées `farline/nord-access-token` et `farline/wireguard-key` dans le Gestionnaire d'identifiants (Informations d'identification Windows).

## Fonctionnement

| Partie | Tourne en tant que | Rôle |
|---|---|---|
| `farline.exe` | Toi | L'interface (Tauri, Vue). Parle à NordVPN pour la liste des serveurs et ta clé WireGuard, et au service par un canal nommé local. Ne tourne jamais en administrateur. |
| `farline-service.exe` | LocalSystem | Le service gestionnaire. Vérifie auprès de NordVPN que le serveur demandé existe vraiment, écrit la configuration WireGuard (chiffrée avec DPAPI), démarre le tunnel, tient la garde du pare-feu et rapporte l'état. |
| `tunnel.dll`, `wireguard.dll` | LocalSystem | Le service tunnel et le pilote WireGuardNT officiels de WireGuard, non modifiés. |

Sous Linux, l'interface est `/usr/bin/farline` et le service un seul démon root, `farline.service`, limité par systemd à l'administration du réseau. WireGuard est dans le noyau ; le démon pose les routes, le DNS (systemd-resolved, ou `/etc/resolv.conf` sans lui) et une table nftables, `inet farline`. L'interface lui parle par un socket Unix.

L'interface ne peut pas faire connecter le service à autre chose qu'un serveur NordVPN : le service relit le serveur lui-même et refuse toute adresse ou clé qui ne correspond pas. Plus de détails dans [docs/ipc.md](docs/ipc.md) et [SECURITY.md](SECURITY.md) (en anglais).

## Limites

- x64 seulement. Pas de Flatpak ni d'AppImage : le service a besoin d'un paquet système.
- IPv4 seulement : les serveurs NordLynx n'ont pas d'IPv6, donc l'IPv6 est bloqué pendant la connexion.
- Pas de serveurs obfusqués, Double VPN, Onion ou à IP dédiée.
- Binaires non signés (voir Installation).

## Compiler depuis les sources

Prérequis : Rust (la version de `rust-toolchain.toml`), Node.js 24, pnpm, Visual Studio Build Tools avec la charge de travail C++, Git.

```powershell
# Binaires WireGuard, depuis les sources officielles épinglées (télécharge sa propre chaîne Go)
.\scripts\build-wireguard-deps.ps1
pnpm install
pnpm tauri build          # installeur dans target\release\bundle\nsis\
```

Pour développer :

```powershell
cargo build --release -p app-service
.\scripts\dev-install.ps1     # en administrateur : installe le service depuis target\release
pnpm tauri dev                # l'interface, avec rechargement à chaud
pnpm --dir ui dev:mock        # l'interface seule dans un navigateur, avec des données factices
```

Vérifications : `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `pnpm --dir ui lint`, `pnpm --dir ui test`, `pnpm --dir ui screenshots` (Playwright). Avant une version, suis [docs/leak-checklist.md](docs/leak-checklist.md).

## Licence

[MIT](LICENSE). Composants tiers et leurs licences : [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). WireGuard est une marque déposée de Jason A. Donenfeld.

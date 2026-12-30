%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
%global _binary_payload w6.xzdio

Name: ruche
Version: %{numero}
Release: 1
Summary: Plusieurs comptes Claude Desktop ouverts en même temps
License: MIT
URL: https://ruche.altplus.dev/
# Chargées à l'ouverture, donc invisibles pour la détection automatique.
Requires: libfontconfig.so.1()(64bit), libxkbcommon.so.0()(64bit), libxkbcommon-x11.so.0()(64bit)
Requires: libX11.so.6()(64bit), libX11-xcb.so.1()(64bit), libXcursor.so.1()(64bit), libXi.so.6()(64bit)
Recommends: xdg-utils, zenity, curl

%description
Chaque compte s'ouvre dans sa propre fenêtre Claude Desktop.
Ruche retrouve, exporte et sauvegarde aussi les chats Claude Code.
Projet indépendant, sans lien avec Anthropic.

%install
cp -a %{racine}/. %{buildroot}/

%files
%defattr(-,root,root)
/usr/bin/ruche
/usr/bin/ruche-tray
/usr/share/applications/ruche.desktop
/usr/share/icons/hicolor/scalable/apps/ruche.svg
/usr/share/doc/ruche

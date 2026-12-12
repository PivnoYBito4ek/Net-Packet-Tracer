# v1.4.7 — NTS

- VPN-демо (Файл → VPN-демо: ACL + IPsec + GRE): трафик между сайтами идёт
  через GRE-туннель, защищённый IPsec (crypto map на WAN-портах,
  ESP поверх GRE виден в Packet Info симуляции).
- ACL BLOCK_HOST на Router 2 отбрасывает ICMP от PC 2 в левую сеть:
  обратный ping красным крестом и причиной ACL, прямой проходит.
- Основная демо-топология (F5) также содержит ACL, IPsec и GRE-туннели
  в конфигурациях маршрутизаторов (show running-config, crypto/akl CLI).

# v1.4.2 — NTS

- Simple PDU (инструмент «✉ PDU», клавиша P): один ICMP-пакет кликами по отправителю
  и получателю; статус Scenario 0 (Successful/Failed) в панели симуляции.
- CLI ping сериями: 4 пакета на оконечных устройствах, 5 на сетевых (IOS).
- ARP-прелюдия в симуляции: при первом обращении — ARP Request (фиолетовый конверт),
  ARP Reply с заполнением ARP-таблиц, затем ICMP Echo; повторный ping идёт без ARP.
- Управление временем: Capture / Forward пошагово, Auto Capture с ползунком скорости,
  переключение Simulation клавишей Shift+S.
- PDU Information: вкладки OSI Model, Inbound/Outbound PDU Details и заголовки;
  при отбрасывании пакета (маршрут, маска/VLAN, ACL, NAT) на конверте красный крестик,
  а в OSI-подробностях — точная причина.
- Фильтры протоколов дополнены STP, CDP, DTP.

"""Broker MQTT uji (127.0.0.1:1883, anonim) + publisher sensor untuk IoT Scanner.
Jalankan: python tools/test_mqtt.py   (butuh: pip install amqtt)
Publish tiap 1 detik ke: factory/line1/temperature, factory/line1/status
"""
import asyncio
import logging
import math

from amqtt.broker import Broker
from amqtt.client import MQTTClient

CONFIG = {
    "listeners": {"default": {"type": "tcp", "bind": "127.0.0.1:1883"}},
    "sys_interval": 5,
    "auth": {"allow-anonymous": True},
    "topic-check": {"enabled": False},
}


async def publisher():
    await asyncio.sleep(1)
    c = MQTTClient()
    await c.connect("mqtt://127.0.0.1:1883/")
    t = 0
    while True:
        t += 1
        await c.publish("factory/line1/temperature", f"{25 + 5 * math.sin(t / 5):.2f}".encode())
        await c.publish("factory/line1/status", b"RUNNING" if t % 20 < 15 else b"IDLE", retain=True)
        await asyncio.sleep(1)


async def main():
    logging.basicConfig(level=logging.WARNING)
    broker = Broker(CONFIG)
    await broker.start()
    print("MQTT test broker aktif di 127.0.0.1:1883")
    await publisher()


asyncio.run(main())

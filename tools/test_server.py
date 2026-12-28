"""Server OPC UA simulasi untuk menguji IoT Scanner (localhost:4840).
Jalankan: python tools/test_server.py   (butuh: pip install asyncua)
"""
import asyncio
import math
import random

from asyncua import Server


async def main():
    server = Server()
    await server.init()
    server.set_endpoint("opc.tcp://127.0.0.1:4840/iot-scanner/test")
    server.set_server_name("IoT Scanner Test Server")
    idx = await server.register_namespace("urn:iot-scanner:test")

    plant = await server.nodes.objects.add_object(idx, "Plant")
    temp = await plant.add_variable(idx, "Temperature", 25.0)
    press = await plant.add_variable(idx, "Pressure", 1.0)
    running = await plant.add_variable(idx, "PumpRunning", True)
    counter = await plant.add_variable(idx, "Counter", 0)
    setpoint = await plant.add_variable(idx, "Setpoint", 50.0)
    await setpoint.set_writable()

    async with server:
        print("Test server aktif di opc.tcp://localhost:4840/iot-scanner/test")
        t = 0
        while True:
            t += 1
            await temp.write_value(25 + 5 * math.sin(t / 5) + random.random())
            await press.write_value(1 + 0.2 * math.cos(t / 7))
            await counter.write_value(t)
            await running.write_value(t % 20 < 15)
            await asyncio.sleep(1)


asyncio.run(main())

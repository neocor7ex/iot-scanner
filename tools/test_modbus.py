"""Server uji Modbus TCP (port 5020) untuk IoT Scanner.
Jalankan: python tools/test_modbus.py   (butuh: pip install pymodbus)
Holding/Input register 0..9 = 100..109, coil 0..7 bergantian.
"""
import asyncio

from pymodbus.datastore import (
    ModbusDeviceContext,
    ModbusSequentialDataBlock,
    ModbusServerContext,
)
from pymodbus.server import StartAsyncTcpServer


async def main():
    store = ModbusDeviceContext(
        di=ModbusSequentialDataBlock(1, [i % 2 for i in range(16)]),
        co=ModbusSequentialDataBlock(1, [i % 2 for i in range(16)]),
        hr=ModbusSequentialDataBlock(1, [100 + i for i in range(32)]),
        ir=ModbusSequentialDataBlock(1, [200 + i for i in range(32)]),
    )
    ctx = ModbusServerContext(devices={1: store}, single=False)
    print("Modbus test server aktif di 127.0.0.1:5020 (unit id 1)")
    await StartAsyncTcpServer(context=ctx, address=("127.0.0.1", 5020))


asyncio.run(main())

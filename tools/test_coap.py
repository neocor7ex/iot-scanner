"""Server uji CoAP (UDP 5683) untuk IoT Scanner.
Jalankan: python tools/test_coap.py   (butuh: pip install aiocoap)
Resource: /sensors/temp (GET), /sensors/humidity (GET), /actuators/led (GET/PUT).
"""
import asyncio

import aiocoap
import aiocoap.resource as resource


class Text(resource.Resource):
    def __init__(self, text):
        super().__init__()
        self.text = text

    async def render_get(self, request):
        return aiocoap.Message(payload=self.text.encode(), content_format=0)

    async def render_put(self, request):
        self.text = request.payload.decode(errors="replace")
        return aiocoap.Message(code=aiocoap.CHANGED, payload=b"")


async def main():
    root = resource.Site()
    root.add_resource(
        [".well-known", "core"], resource.WKCResource(root.get_resources_as_linkheader)
    )
    root.add_resource(["sensors", "temp"], Text("23.5"))
    root.add_resource(["sensors", "humidity"], Text("61"))
    root.add_resource(["actuators", "led"], Text("off"))
    await aiocoap.Context.create_server_context(root, bind=("127.0.0.1", 5683))
    print("CoAP test server aktif di udp://127.0.0.1:5683")
    await asyncio.get_running_loop().create_future()


asyncio.run(main())

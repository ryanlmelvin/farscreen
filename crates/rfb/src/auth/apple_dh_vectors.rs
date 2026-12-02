// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

// Written by scripts/apple-dh-vectors.py. Do not edit: run the script again.

pub(crate) struct Vector {
    pub generator: u16,
    pub prime: &'static str,
    #[allow(dead_code)]
    pub server_private: &'static str,
    pub server_public: &'static str,
    pub client_private: &'static str,
    pub client_public: &'static str,
    pub shared_secret: &'static str,
    pub username: &'static str,
    pub password: &'static str,
    pub filler: &'static str,
    pub credentials: &'static str,
}

pub(crate) const VECTORS: [Vector; 2] = [
    Vector {
        generator: 2,
        prime: "ceee377efd85bd65f49d14018f42103b08334a98d14124c1ad37aa66d96e6eef8363aacc00a90606dd3c350a6a090d6411c7baafe335a17f973b7589af3d9287",
        server_private: "0d6acb3ec694296070e41313b8d164995e9d1eef50d1515a335ef3d4b06c5f92c98839b51b41af47fec9938296eb4e6bf057eb173bfb17a9ec4755d6f4b8a1d3",
        server_public: "4e3cfd36f74f8bb20cf9dea6e8b673112a29ccec861bb1f8b6472c11f53ddc1e17a465166c7d5843254314992fae6191aa042a4027f1e8546183ca4326dc0bfa",
        client_private: "22e6644ad4f41ffede8200540473daac10dbfe8baf2983a755317037eb538167cd34f7bed1d21817f4f160f21aa2ae008693ad1991489f0a7c8f3474bd73bcf4",
        client_public: "403e762c06dcf666f9d05fb854d3c3be14fee4651a747af343c934bab77d4ac6c87f964f73f5a4b88f11beeff6880e92ca5a55d0e915692ee3be3ad2dd4843be",
        shared_secret: "ba3ed406aba8b0df8c2077aeb573395546c03efaec62bee50da14739a353f26ac602eb7ec29c317ff413256bed0f18f944961fd357e98bba426326008cff9ed6",
        username: "ryan",
        password: "correct horse battery staple",
        filler: "44f54599072c1990b8ab78bc0e532339be41aa29cfb58af7d38b2d25588b415563e14ce0a59d03a10b9b7f483019d484df2d2a78eb0a983118005c6773a730e70e85f770237d876f7019a4fb8f62e9002e5247521b31a43a3ea5409f5db6541af6f0c55ed0707ec382099d780f99432f4887ef4329e5019b5a3dd035b5e40e0c",
        credentials: "5a2b55015fb791a936bc5aa39df4dda145880fd722bd16589813cee20c908f8ca00aa2366f7d6a44854132f7edcd1a8446ef0e6adfe7863a2c7ed83e57da9f38d0c7c04c89e4eb5c59e096b04ea202f74aa69c6eb23363165f4c1c653c3df9be6a91ff8ac89d0792fdc47be96f9f243f16fab6cbad0be5f17ac412c254ed7675",
    },
    Vector {
        generator: 2,
        prime: "ceee377efd85bd65f49d14018f42103b08334a98d14124c1ad37aa66d96e6eef8363aacc00a90606dd3c350a6a090d6411c7baafe335a17f973b7589af3d9287",
        server_private: "1ec0699b006eb66f8a5fb372cb60b8c4a11deff27efcbd028b558af6ac42e7dd5cd2fe8e2dc494bc197ca62c6a26d7c8e9131901b3fd55a3e5417e9335408ba8",
        server_public: "1739207bfb3ab5b90fb408c7d69e19035d1a436cd0f72f3cd8ba985c81bce34610a2856b77201b6b082129868a1c5e95fbcab21a14121c8fb47b15f75085d133",
        client_private: "1bce127695f93c50ed9f8fae8fa816d440766120ee60ccbdf6ce4e579c92ddfd1e6d7fcbad080372e9a5d1f41c38f720fbee2c33bce58ad150f6928348fe2f26",
        client_public: "2f4cb0735baed4064fb2bbfd3722027caeb0d33b001ce411ae8b6321024199f368f22365effd7581f8d6a5398f2da920a0d6d55d9e7f1a33b91ad090a11f94cc",
        shared_secret: "006ea7e02ef399ffa1e7f5f4f25483eeb5a3a3b2cde6a4a87df0893133dce4a0dae11fe91bbe9773a12609ad3a37e99742c2c3e9f36e034f0d7961d96ebd1c4b",
        username: "administrator",
        password: "p@ss word/63",
        filler: "72affa1838152b64bf0cb0a7890fa661e3c1180b0b3171d36b9e2118ade1cc9dc763d0ade2cdbc3d3f5e36300d3c3fe3aec2a700f6955d3e04a07d495dac347cfffec3668ed5fe916eeccc2257076b55b7cf492fd06bca82cf3f94df62165ed9da5baeaaf0232ba3be88119f44a83067b520d679b500b01c36c870c7953c9f0c",
        credentials: "c5d26295675221e4dddaed9d4d2269445de0993b7a13e61be5f06fab7b910ab8b3adc63cd8fe6de008b31535302c8d5883c68e4beb9658ef250d02533dfb4ee61fe6f58da21c2f351210806c11e994a65d362318ac7c799a2e65a083143d477a935c48bbcfb3941d8801b52d9038af87b17e6648d7be9f6178b1cd44358ecd5c",
    },
];

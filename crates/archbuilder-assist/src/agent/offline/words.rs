//! The words of a sentence about a standing building, in Turkish and English, and what they mean.
//!
//! A word is compared without its accents and in lower case, so `MUTFAĞI` and `mutfagi` are the
//! same. A Turkish word may have endings after the stem of a table; an ending is only taken when
//! it is made of the endings the language has, so `kapalı` is not `kapı`.

use std::sync::OnceLock;

use crate::agent::sentence::{NUMBERS, number};
use crate::complete::Part;
use crate::plan::Use;

/// What is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Act {
    Grow,
    Shrink,
    Widen,
    Narrow,
    Lengthen,
    Shorten,
    Raise,
    Lower,
    Split,
    Merge,
    Delete,
    Add,
    Move,
    Change,
    Make,
    Rename,
    Furnish,
    Clear,
    Connect,
    Complete,
    Undo,
    List,
}

impl Act {
    /// 1 to make something larger, -1 to make it smaller.
    pub(super) fn sign(self) -> Option<f64> {
        match self {
            Self::Grow | Self::Widen | Self::Lengthen | Self::Raise => Some(1.0),
            Self::Shrink | Self::Narrow | Self::Shorten | Self::Lower => Some(-1.0),
            _ => None,
        }
    }
}

/// What it is done to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Thing {
    Room,
    Wall,
    Window,
    Door,
    /// The door of the building.
    FrontDoor,
    Opening,
    Storey,
    Dwelling,
    Roof,
    Balcony,
    /// A garage, a terrace, a pool and what else stands beside the house.
    Outside(crate::outside::Kind),
    Building,
    Facade,
    Furniture,
    Stair,
    Elevator,
    /// A step of a stair.
    Step,
    Column,
    Name,
    Number,
    Type,
    Use,
    Problem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dim {
    Area,
    Width,
    Height,
    Depth,
    Sill,
    Pitch,
    Overhang,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unit {
    Meter,
    Centimeter,
    Millimeter,
    Square,
    Degree,
    Percent,
}

/// A storey by its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Floor {
    Ground,
    Top,
    Bottom,
    Basement,
    Upper,
    Lower,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ask {
    HowMany,
    HowLarge,
    Which,
    What,
}

/// The meaning of a word or a few words.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Lex {
    Do(Act),
    /// An adjective: `wider`, `daha büyük`.
    As(Act),
    Thing(Thing),
    Dim(Dim),
    Unit(Unit),
    /// A compass side as the tools name it.
    Side(&'static str),
    /// Left, right, front, back: not a side of the plan.
    OtherSide,
    Floor(Floor),
    Use(Use),
    /// Which of several rooms of a use: words that mean the same in a room name.
    Which(&'static [&'static str]),
    Part(Part),
    /// A piece of furniture as `edit_furniture` names it.
    Piece(&'static str),
    All,
    Picked,
    It,
    Between,
    Above,
    Like,
    /// The request before, done to something else: `do the same`.
    Same,
    More,
    To,
    By,
    From,
    With,
    Ask(Ask),
    Outside,
    /// `3 metre uzağa`: how far from the house.
    Away,
    Outward,
    Inward,
    Half,
    Shape(&'static str),
    Leaf(&'static str),
    Exterior,
    Interior,
    Numbered,
    Nth(u32),
    Last,
    New,
    Most,
    Rules,
    /// `which rooms have no window`.
    None,
    /// Drops an open question.
    Never,
    Yes,
    /// Changes the sense of the sentence so that it cannot be carried out.
    Except,
    /// The rooms or storeys beside it are left as they are.
    Without,
    And,
    Then,
    Filler,
}

use crate::outside::Kind as O;
use Act as A;
use Lex as L;
use Thing as T;

const MAIN: &[&str] = &["ebeveyn", "ana", "main", "master", "parent"];
const CHILD: &[&str] = &["çocuk", "child", "kid", "nursery"];
const GUEST: &[&str] = &["misafir", "guest"];
const DINING: &[&str] = &["yemek", "dining"];

/// The rows both languages have: the phrases of one meaning are separated by `|`.
const COMMON: &[(Lex, &str)] = &[
    (L::Unit(Unit::Square), "m2|sqm"),
    (L::Unit(Unit::Meter), "m|mt"),
    (L::Unit(Unit::Centimeter), "cm"),
    (L::Unit(Unit::Millimeter), "mm"),
    (L::Unit(Unit::Percent), "%"),
    (L::Unit(Unit::Degree), "°"),
    (L::And, "&"),
    (L::And, ","),
    (L::Then, ";"),
    (L::Use(Use::Wc), "wc"),
    (L::Filler, "x|\"|'|“|”|(|)|:|-|–|…"),
];

const TURKISH: &[(Lex, &str)] = &[
    // What is done; `yap` takes its sense from the adjective beside it.
    (
        L::Do(A::Grow),
        "büyüt|büyü|arttır|artır|çoğalt|büyültün|büyült",
    ),
    (L::Do(A::Shrink), "küçült|küçül|azalt|eksilt"),
    (L::Do(A::Widen), "genişlet|genişle|enlet"),
    (L::Do(A::Narrow), "daralt|daral"),
    (L::Do(A::Lengthen), "uzat|uza|derinleştir"),
    (L::Do(A::Shorten), "kısalt|kısal"),
    (L::Do(A::Raise), "yükselt|yüksel|dikleştir"),
    (L::Do(A::Lower), "alçalt|alçal|düşür|indir"),
    (L::Do(A::Split), "böl|ayır|bölüştür"),
    (L::Do(A::Merge), "birleştir|kaynaştır"),
    (L::Do(A::Delete), "sil|kaldır|yık|çıkar|iptal et|yok et"),
    (
        L::Do(A::Add),
        "ekle|koy|aç|yerleştir|oluştur|kondur|çık|ilave et|inşa et|ör",
    ),
    (L::Do(A::Move), "taşı|kaydır|çek|ötele|it|al"),
    (L::Do(A::Change), "değiştir|dönüştür|çevir"),
    (L::Do(A::Make), "yap|olsun|ayarla|getir|olmalı|olacak"),
    (L::Do(A::Rename), "adlandır|ad ver|isim ver"),
    (L::Do(A::Furnish), "döşe|tefriş et|mobilyala"),
    (L::Do(A::Clear), "boşalt|temizle"),
    (L::Do(A::Connect), "bağla|bağlansın"),
    (L::Do(A::Complete), "tamamla|bitir"),
    (
        L::Do(A::Undo),
        "geri al|yaptığını geri al|yaptığın değişikliği geri al|yaptıklarını geri al|vazgeç|eskisi daha iyiydi|eskisi daha iyi|eski hali daha iyiydi|eski haline getir|eski haline döndür",
    ),
    (L::Do(A::List), "göster|listele|sırala|say|söyle|anlat"),
    (L::As(A::Grow), "büyük|fazla"),
    (L::As(A::Shrink), "küçük|az"),
    (L::As(A::Widen), "geniş"),
    (L::As(A::Narrow), "dar"),
    (L::As(A::Lengthen), "uzun|derin"),
    (L::As(A::Shorten), "kısa"),
    (L::As(A::Raise), "yüksek|dik"),
    (L::As(A::Lower), "alçak|yatık"),
    // What it is done to.
    (L::Thing(T::Room), "oda|mahal|mekan"),
    (L::Thing(T::Wall), "duvar|bölme"),
    (L::Thing(T::Window), "pencere|cam"),
    (L::Thing(T::FrontDoor), "giriş kapı|dış kapı|sokak kapı"),
    (L::Thing(T::Door), "kapı"),
    (L::Thing(T::Opening), "açıklık|boşluk"),
    (L::Thing(T::Storey), "kat"),
    (L::Thing(T::Dwelling), "daire|konut"),
    (L::Thing(T::Roof), "çatı|dam"),
    (L::Thing(T::Balcony), "balkon"),
    (
        L::Thing(T::Outside(O::Garage)),
        "garaj|kapalı garaj|oto garaj",
    ),
    (
        L::Thing(T::Outside(O::Carport)),
        "araç sundurma|araba sundurma|otopark sundurma|açık garaj|carport",
    ),
    (L::Thing(T::Outside(O::Terrace)), "teras"),
    (
        L::Thing(T::Outside(O::Veranda)),
        "veranda|üstü kapalı teras|kapalı teras|örtülü teras",
    ),
    (L::Thing(T::Outside(O::Pool)), "havuz|yüzme havuz"),
    (L::Thing(T::Outside(O::GardenWall)), "bahçe duvar"),
    (
        L::Thing(T::Outside(O::BoundaryWall)),
        "sınır duvar|parsel duvar|arsa duvar|çevre duvar|ihata duvar|çit",
    ),
    (L::Away, "uzak|uzaklık|mesafe"),
    (L::Thing(T::Building), "ev|bina|yapı|apartman|villa"),
    (L::Thing(T::Facade), "cephe|kenar|taraf|yön|yan"),
    (L::Thing(T::Furniture), "mobilya|eşya|tefriş"),
    // Furniture by the piece.
    (L::Piece("bed_double"), "çift kişilik yatak"),
    (L::Piece("bed_single"), "tek kişilik yatak"),
    (L::Piece("nightstand"), "komodin"),
    (L::Piece("wardrobe"), "gardırop|giysi dolap|elbise dolap"),
    (L::Piece("cabinet"), "dolap|mutfak dolap"),
    (L::Piece("dresser"), "şifonyer"),
    (L::Piece("desk"), "çalışma masa"),
    (L::Piece("dining_table"), "yemek masa"),
    (L::Piece("round_table"), "yuvarlak masa"),
    (L::Piece("coffee_table"), "sehpa|orta sehpa"),
    (L::Piece("table"), "masa"),
    (L::Piece("office_chair"), "ofis koltuk"),
    (L::Piece("chair"), "sandalye"),
    (L::Piece("armchair"), "koltuk|tekli koltuk"),
    (L::Piece("sofa_two"), "ikili kanepe|ikili koltuk"),
    (L::Piece("sofa_three"), "üçlü kanepe|üçlü koltuk"),
    (L::Piece("sofa"), "kanepe|çekyat"),
    (L::Piece("tv_unit"), "televizyon ünite|tv ünite|televizyon"),
    (L::Piece("bookshelf"), "kitaplık|kitap raf"),
    (L::Piece("bathtub"), "küvet"),
    (L::Piece("shower"), "duş kabin|duşakabin"),
    (L::Piece("refrigerator"), "buzdolap|buz dolap"),
    (L::Piece("cooker"), "ocak|fırın"),
    (L::Piece("dishwasher"), "bulaşık makine"),
    (L::Piece("washing_machine"), "çamaşır makine"),
    (L::Thing(T::Stair), "merdiven"),
    (L::Thing(T::Elevator), "asansör"),
    (L::Thing(T::Step), "basamak|rıht"),
    (L::Thing(T::Column), "kolon"),
    (L::Thing(T::Name), "ad|isim|ismi"),
    (L::Thing(T::Number), "numara"),
    (L::Thing(T::Type), "tip|tür"),
    (L::Thing(T::Use), "kullanım|işlev"),
    (L::Thing(T::Problem), "sorun|uyarı|hata|problem|eksik"),
    (L::Dim(Dim::Area), "alan|yüzölçüm"),
    (L::Dim(Dim::Width), "genişlik|en"),
    (L::Dim(Dim::Height), "yükseklik|boy"),
    (L::Dim(Dim::Depth), "derinlik|uzunluk"),
    (L::Dim(Dim::Sill), "denizlik|parapet"),
    (L::Dim(Dim::Pitch), "eğim"),
    (L::Dim(Dim::Overhang), "saçak"),
    (L::Unit(Unit::Square), "metrekare|metre kare"),
    (L::Unit(Unit::Meter), "metre"),
    (L::Unit(Unit::Centimeter), "santim|santimetre"),
    (L::Unit(Unit::Millimeter), "milim|milimetre"),
    (L::Unit(Unit::Percent), "yüzde"),
    (L::Unit(Unit::Degree), "derece"),
    (L::Side("north"), "kuzey"),
    (L::Side("south"), "güney"),
    (L::Side("east"), "doğu"),
    (L::Side("west"), "batı"),
    (L::OtherSide, "sol|sağ|ön|arka"),
    (L::Floor(Floor::Ground), "zemin kat|giriş kat|zemin"),
    (L::Floor(Floor::Top), "en üst kat|son kat|en üst"),
    (L::Floor(Floor::Bottom), "en alt kat|en alt"),
    (L::Floor(Floor::Basement), "bodrum kat|bodrum"),
    (L::Floor(Floor::Upper), "üst kat|yukarı kat"),
    (L::Floor(Floor::Lower), "alt kat|aşağı kat"),
    // Rooms.
    (L::Use(Use::Living), "salon|oturma oda|oturma"),
    (L::Use(Use::Kitchen), "mutfak|açık mutfak"),
    (L::Use(Use::Bedroom), "yatak oda|yatak"),
    (L::Use(Use::Bath), "banyo|duş"),
    (L::Use(Use::Wc), "tuvalet|lavabo|hela"),
    (L::Use(Use::Hall), "hol|antre|giriş"),
    (L::Use(Use::Corridor), "koridor"),
    (
        L::Use(Use::Stair),
        "merdiven holü|merdiven kova|merdiven boşluk|merdiven daire|merdiven oda|merdiven ev",
    ),
    (L::Use(Use::Storage), "depo|kiler|giyinme oda"),
    (L::Use(Use::Lobby), "giriş holü|lobi"),
    (L::Use(Use::Office), "çalışma oda|ofis|büro"),
    (L::Use(Use::Shop), "dükkan|mağaza|iş yeri|işyeri"),
    (L::Use(Use::Meeting), "toplantı oda|toplantı salon"),
    (
        L::Use(Use::Waiting),
        "bekleme|bekleme salon|bekleme oda|bekleme alan",
    ),
    (L::Use(Use::Consulting), "muayene oda|muayene"),
    (
        L::Use(Use::MultiPurpose),
        "çok amaçlı salon|konferans salon",
    ),
    (L::Use(Use::Classroom), "derslik|sınıf"),
    (L::Use(Use::Library), "kütüphane"),
    (L::Use(Use::Laboratory), "laboratuvar"),
    (L::Use(Use::Archive), "arşiv"),
    (L::Use(Use::Technical), "teknik oda|çamaşır oda|çamaşırlık"),
    (L::Which(MAIN), "ebeveyn|ana"),
    (L::Which(CHILD), "çocuk"),
    (L::Which(GUEST), "misafir"),
    (L::Which(DINING), "yemek"),
    // Parts of a project.
    (
        L::Part(Part::Site),
        "vaziyet plan|vaziyet|arsa plan|arsa|otopark|park yer|peyzaj|bahçe|arazi",
    ),
    (
        L::Part(Part::Structure),
        "taşıyıcı sistem|taşıyıcı|statik|strüktür|temel|kolon ve kiriş|kolon kiriş",
    ),
    (
        L::Part(Part::Services),
        "tesisat|elektrik|mekanik|ısıtma|su tesisat|havalandırma",
    ),
    (
        L::Part(Part::Drawings),
        "çizim|pafta|kat plan|kesit|görünüş|ölçülendirme|metraj",
    ),
    (L::Thing(T::Building), "proje"),
    // The words between them.
    (L::All, "tüm|bütün|hepsi|her|tamamı|bütünü|hepsini|her iki"),
    (L::Picked, "seçili|seçilen|seçim|bu|şu"),
    (
        L::It,
        "bunu|bunun|buna|bunlar|bunları|şunu|onu|onun|ona|onları|o",
    ),
    (L::Between, "arası|arasına|arasında|arasındaki"),
    (L::Above, "üstüne|üzerine|üstünde|üzerinde|üste|en üste"),
    (L::Like, "gibi|aynısı|aynı|benzer|kopya|kopyala"),
    (L::Same, "aynı şeyi|aynı işlemi|aynı değişikliği"),
    (L::More, "daha|biraz daha"),
    (L::With, "ile"),
    (L::Outside, "dışarı|dışarıya|dışarıdan|sokağa"),
    (L::Outward, "dışa|dışa doğru|dışarı doğru"),
    (L::Inward, "içe|içeri|içeriye|içe doğru|içeri doğru"),
    (L::Half, "yarım|ikiye|yarı|yarısı"),
    (L::Shape("flat"), "düz çatı|teras çatı|düz"),
    (L::Shape("gable"), "beşik çatı|beşik"),
    (L::Shape("hip"), "kırma çatı|kırma"),
    (L::Shape("shed"), "sundurma çatı|sundurma|tek eğimli"),
    (L::Leaf("double_swing"), "çift kanat|çift kanatlı"),
    (L::Leaf("single_swing"), "tek kanat|tek kanatlı"),
    (L::Leaf("sliding"), "sürgülü|sürme"),
    (L::Leaf("folding"), "katlanır"),
    (L::Leaf("fixed"), "sabit"),
    (L::Exterior, "dış"),
    (L::Interior, "iç"),
    (L::Numbered, "numaralı|nolu|no"),
    (L::Nth(1), "ilk"),
    (L::Last, "son|sonuncu"),
    (L::New, "yeni"),
    (L::Most, "en büyük|en küçük"),
    (L::Rules, "kural|kuralların|yönetmelik|standart|asgari"),
    (
        L::Yes,
        "evet|tamam|olur|peki|öyle yap|öyle yapalım|öyle olsun|böyle yap|bunu yap|onu yap|dediğini yap|uygun|kabul",
    ),
    (L::None, "yok|olmayan|bulunmayan"),
    (L::Never, "hiçbiri|iptal|boşver|boş ver"),
    (L::Without, "hariç|dışında|haricinde"),
    (
        L::Except,
        "yerine|eğer|ancak|sakın|değil|olmasın|yalnızca eğer",
    ),
    (
        L::Ask(Ask::HowLarge),
        "kaç metrekare|kaç m2|ne kadar|kaç metre|kaç m|ne büyüklükte",
    ),
    (L::Ask(Ask::HowMany), "kaç tane|kaç adet|kaç|sayısı"),
    (L::Ask(Ask::Which), "hangi|hangisi|hangileri"),
    (
        L::Ask(Ask::What),
        "ne|nedir|neler|nelerdir|nasıl|nerede|nerde|nerededir|neresinde",
    ),
    (L::And, "ve|hem|ayrıca|bir de"),
    (L::Then, "sonra|ardından|daha sonra|ondan sonra"),
    (
        L::Filler,
        "ama|fakat|bir|birer|tane|adet|da|de|lütfen|bana|biraz|olan|olarak|kadar|doğru|ki|mı|mi|mısın|misin|\
         musun|müsün|mısınız|misiniz|musunuz|müsünüz|istiyorum|isterim|istiyoruz|var|içeren|için|\
         şekilde|hale|haline|tarafından|hemen|şimdi|hadi|rica|ederim|kendi|bulunan|\
         içindeki|içinde|yanına|toplam|net|brüt|ölçüsü|olsa|güzelce|biçimde|adlı|isimli|\
         kısım|kısmı|bölüm|parça|mevcut|şey|azıcık|çok|istediğinden|istediği|gereken|dakiler|büyüklüğü|\
         ortadan|ortasından|tam ortadan|eşit|acaba|rica etsem|zahmet olmazsa|zahmet|mümkünse|\
         mümkün mü|mümkün|olur mu|nasıl olur|ne dersin|ne dersiniz|miyiz|muyuz|bi|bir şey|yani|\
         merhaba|selam|günaydın|kolay gelsin|hocam|arkadaşlar|arkadaşım|abi|teşekkürler|\
         teşekkür ederim|sağ ol|sağol|müşteri|işveren|bulmuş|bulmuşlar|istiyor|istiyorlar|diyor|\
         dedi|kalmış|kalıyor|geldi|duruyor|görünüyor|bence|sanırım|galiba|sanki|aslında|orada|\
         burada|oraya|buraya|bakar|bakan|bakacak|yaklaşık|civarı|civarında|oldu|oluyor|olmuş|artık|harika|süper|güzel|araçlık|arabalık|\
         etrafına|etrafındaki|etrafını|çevresine|çevresindeki|çevresini",
    ),
];

const ENGLISH: &[(Lex, &str)] = &[
    (L::Do(A::Grow), "enlarge|increase|expand|grow"),
    (L::Do(A::Shrink), "shrink|reduce|decrease"),
    (L::Do(A::Widen), "widen|broaden"),
    (L::Do(A::Narrow), "narrow"),
    (L::Do(A::Lengthen), "extend|lengthen|deepen"),
    (L::Do(A::Shorten), "shorten"),
    (L::Do(A::Raise), "raise|steepen"),
    (L::Do(A::Lower), "lower"),
    (L::Do(A::Split), "split|divide"),
    (L::Do(A::Merge), "merge|join|combine|unite"),
    (
        L::Do(A::Delete),
        "delete|remove|demolish|take away|take out|get rid of|erase",
    ),
    (
        L::Do(A::Add),
        "add|insert|put|place|build|create|install|would like a|would like an|need a|need an|\
         needs a|needs an|want a|want an|wants a|wants an",
    ),
    (L::Do(A::Move), "move|shift|slide|push|pull"),
    (L::Do(A::Change), "change|convert|turn|replace|switch"),
    (
        L::Do(A::Make),
        "make|set|should be|should have|must be|give|let",
    ),
    (L::Do(A::Rename), "rename|call"),
    (L::Do(A::Furnish), "furnish"),
    (L::Do(A::Clear), "clear|empty"),
    (L::Do(A::Connect), "connect|link"),
    (L::Do(A::Complete), "complete|finish"),
    (
        L::Do(A::Undo),
        "undo|take back|revert|take it back|take that back|it was better before",
    ),
    (L::Do(A::List), "show|list|tell me|tell|describe"),
    (
        L::As(A::Grow),
        "bigger|larger|greater|more spacious|over|more than",
    ),
    (L::As(A::Shrink), "smaller|less|below|under"),
    (L::As(A::Widen), "wider|broader"),
    (L::As(A::Narrow), "narrower"),
    (L::As(A::Lengthen), "longer|deeper"),
    (L::As(A::Shorten), "shorter"),
    (L::As(A::Raise), "higher|taller|steeper"),
    (L::As(A::Lower), "flatter|shallower"),
    (L::Thing(T::Room), "room|space"),
    (L::Thing(T::Wall), "wall|partition"),
    (L::Thing(T::Window), "window"),
    (L::Thing(T::FrontDoor), "front door|entrance door|main door"),
    (L::Thing(T::Door), "door"),
    (L::Thing(T::Opening), "opening"),
    (L::Thing(T::Storey), "storey|story|stories|floor|level"),
    (L::Thing(T::Dwelling), "flat|apartment|dwelling|unit"),
    (L::Thing(T::Roof), "roof"),
    (L::Thing(T::Balcony), "balcony|balconies"),
    (L::Thing(T::Outside(O::Garage)), "garage"),
    (L::Thing(T::Outside(O::Carport)), "carport|car port"),
    (L::Thing(T::Outside(O::Terrace)), "terrace|patio|deck"),
    (
        L::Thing(T::Outside(O::Veranda)),
        "veranda|porch|covered terrace|roofed terrace",
    ),
    (L::Thing(T::Outside(O::Pool)), "pool|swimming pool"),
    (L::Thing(T::Outside(O::GardenWall)), "garden wall"),
    (
        L::Thing(T::Outside(O::BoundaryWall)),
        "boundary wall|perimeter wall|plot wall|fence",
    ),
    (L::OtherSide, "behind"),
    (L::Away, "away|distance"),
    (L::Thing(T::Building), "house|building|block|project|model"),
    (L::Thing(T::Facade), "side|facade|façade|face|end"),
    (L::Thing(T::Furniture), "furniture"),
    // Furniture by the piece.
    (L::Piece("bed_double"), "double bed"),
    (L::Piece("bed_single"), "single bed"),
    (L::Piece("bed"), "bed"),
    (L::Piece("nightstand"), "nightstand|bedside table"),
    (L::Piece("wardrobe"), "wardrobe|closet"),
    (L::Piece("cabinet"), "cabinet|cupboard"),
    (L::Piece("dresser"), "dresser"),
    (L::Piece("desk"), "desk|writing desk"),
    (L::Piece("dining_table"), "dining table"),
    (L::Piece("round_table"), "round table"),
    (L::Piece("coffee_table"), "coffee table"),
    (L::Piece("table"), "table"),
    (L::Piece("office_chair"), "office chair"),
    (L::Piece("chair"), "chair"),
    (L::Piece("armchair"), "armchair"),
    (L::Piece("sofa"), "sofa|couch"),
    (L::Piece("tv_unit"), "tv|tv unit|television"),
    (L::Piece("bookshelf"), "bookshelf|bookcase"),
    (L::Piece("bathtub"), "bathtub"),
    (L::Piece("washbasin"), "washbasin|basin"),
    (L::Piece("refrigerator"), "refrigerator|fridge"),
    (L::Piece("cooker"), "cooker|stove|oven"),
    (L::Piece("dishwasher"), "dishwasher"),
    (L::Piece("washing_machine"), "washing machine"),
    (L::Thing(T::Stair), "stair|staircase"),
    (L::Thing(T::Elevator), "elevator|lift"),
    (L::Thing(T::Step), "step|riser|tread"),
    (L::Thing(T::Column), "column"),
    (L::Thing(T::Name), "name"),
    (L::Thing(T::Type), "type"),
    (L::Thing(T::Use), "use"),
    (L::Thing(T::Problem), "problem|warning|error|issue"),
    (L::Dim(Dim::Area), "area"),
    (L::Dim(Dim::Width), "width|wide"),
    (L::Dim(Dim::Height), "height|high|tall"),
    (L::Dim(Dim::Depth), "depth|deep|length|long"),
    (L::Dim(Dim::Sill), "sill"),
    (L::Dim(Dim::Pitch), "pitch|slope"),
    (L::Dim(Dim::Overhang), "overhang|eaves"),
    (L::Unit(Unit::Square), "square meter|square metre|sq m"),
    (L::Unit(Unit::Meter), "meter|metre"),
    (L::Unit(Unit::Centimeter), "centimeter|centimetre"),
    (L::Unit(Unit::Millimeter), "millimeter|millimetre"),
    (L::Unit(Unit::Percent), "percent"),
    (L::Unit(Unit::Degree), "degree"),
    (L::Side("north"), "north|northern|northward"),
    (L::Side("south"), "south|southern|southward"),
    (L::Side("east"), "east|eastern|eastward"),
    (L::Side("west"), "west|western|westward"),
    (L::OtherSide, "left|right|front|back|rear"),
    (
        L::Floor(Floor::Ground),
        "ground floor|ground storey|ground level|ground",
    ),
    (
        L::Floor(Floor::Top),
        "top storey|top floor|top story|top level|top one|top|uppermost floor",
    ),
    (
        L::Floor(Floor::Bottom),
        "lowest floor|lowest storey|bottom floor|bottom storey",
    ),
    (L::Floor(Floor::Basement), "basement|cellar"),
    (L::Floor(Floor::Upper), "upper floor|upper storey|upstairs"),
    (
        L::Floor(Floor::Lower),
        "lower floor|lower storey|downstairs",
    ),
    (
        L::Use(Use::Living),
        "living room|living|lounge|sitting room",
    ),
    (L::Use(Use::Kitchen), "kitchen|open kitchen"),
    (L::Use(Use::Bedroom), "bedroom|bed room"),
    (L::Use(Use::Bath), "bathroom|bath|shower room"),
    (L::Use(Use::Wc), "toilet|powder room|restroom"),
    (
        L::Use(Use::Stair),
        "stairwell|stair hall|staircase hall|stair room|stair enclosure",
    ),
    (L::Use(Use::Hall), "hall|entrance|foyer"),
    (L::Use(Use::Corridor), "corridor|hallway"),
    (L::Use(Use::Storage), "storage|store|pantry|closet"),
    (L::Use(Use::Lobby), "entrance hall|lobby"),
    (L::Use(Use::Office), "office|study"),
    (L::Use(Use::Shop), "shop"),
    (L::Use(Use::Meeting), "meeting room"),
    (L::Use(Use::Waiting), "waiting room|waiting area"),
    (L::Use(Use::Consulting), "consulting room|examination room"),
    (
        L::Use(Use::MultiPurpose),
        "multipurpose room|multipurpose hall",
    ),
    (L::Use(Use::Classroom), "classroom"),
    (L::Use(Use::Library), "library"),
    (L::Use(Use::Laboratory), "laboratory|lab"),
    (L::Use(Use::Archive), "archive"),
    (L::Use(Use::Technical), "technical room|plant room|laundry"),
    (L::Which(MAIN), "main|master"),
    (L::Which(CHILD), "children's|children|child|kid"),
    (L::Which(GUEST), "guest"),
    (L::Which(DINING), "dining"),
    (
        L::Part(Part::Site),
        "site plan|site|plot|parking|landscape|garden|car park",
    ),
    (
        L::Part(Part::Structure),
        "structure|structural|foundation|columns and beams|load bearing",
    ),
    (
        L::Part(Part::Services),
        "services|plumbing|electricity|heating|ventilation|installations",
    ),
    (
        L::Part(Part::Drawings),
        "drawing|sheet|floor plan|section|elevation|dimensions|schedule",
    ),
    (L::All, "all|every|each|both|everything|everywhere"),
    (L::Picked, "selected|selection|this|these"),
    (L::It, "it|them|its|that|those|they|their"),
    (L::Between, "between"),
    (L::Above, "above|on top of|on top"),
    (L::Like, "like|same as|copy of|copy|identical to"),
    (
        L::Same,
        "do the same|do the same thing|same thing|the same thing",
    ),
    (L::More, "more|another|again"),
    (L::To, "to|into|toward|towards|as"),
    (L::By, "by"),
    (L::From, "from|than"),
    (L::With, "with"),
    (L::Outside, "outside|outdoors"),
    (L::Outward, "outward|outwards|out"),
    (L::Inward, "inward|inwards"),
    (L::Half, "half|in two|into two|in half"),
    (L::Shape("flat"), "flat roof"),
    (L::Shape("gable"), "gable roof|gable|gabled"),
    (L::Shape("hip"), "hip roof|hipped roof|hip|hipped"),
    (L::Shape("shed"), "shed roof|shed|mono pitch"),
    (L::Leaf("double_swing"), "double"),
    (L::Leaf("single_swing"), "single leaf"),
    (L::Leaf("sliding"), "sliding"),
    (L::Leaf("folding"), "folding"),
    (L::Leaf("fixed"), "fixed"),
    (L::Exterior, "exterior|outer|external"),
    (L::Interior, "interior|inner|internal"),
    (L::Numbered, "number|no"),
    (L::Nth(1), "first"),
    (L::Nth(2), "second"),
    (L::Nth(3), "third"),
    (L::Nth(4), "fourth"),
    (L::Nth(5), "fifth"),
    (L::Nth(6), "sixth"),
    (L::Nth(7), "seventh"),
    (L::Nth(8), "eighth"),
    (L::Nth(9), "ninth"),
    (L::Nth(10), "tenth"),
    (L::Last, "last"),
    (L::New, "new"),
    (L::Most, "largest|biggest|smallest"),
    (L::Rules, "rule|regulation|minimum|standard"),
    (
        L::Yes,
        "yes|ok|okay|sure|do that|do it|do so|go ahead|please do|agreed",
    ),
    (L::None, "no|without any|with no"),
    (L::Never, "none|neither|cancel|never mind|forget it"),
    (
        L::Without,
        "except|except for|but not|other than|apart from|excluding",
    ),
    (
        L::Except,
        "unless|if|don't|do not|not|without|never|instead of|only if",
    ),
    (
        L::Ask(Ask::HowLarge),
        "how large|how big|what size|how many square meters|how wide|how high",
    ),
    (L::Ask(Ask::HowMany), "how many|number of|count"),
    (L::Ask(Ask::Which), "which"),
    (L::Ask(Ask::What), "what|where"),
    (L::And, "and|also|plus|as well as"),
    (L::Then, "then|and then|after that|afterwards"),
    (
        L::Filler,
        "a|an|the|of|on|in|at|for|is|are|be|there|please|can|could|would|you|i|me|my|we|our|us|want|\
         like to|i'd|need|do|does|have|has|bit|little|slightly|one|now|just|off|here|which is|\
         total|net|size|part|piece|stands|standing|ask|allow|require|direction|up|down|so|s|\
         existing|current|look|looks|project's|too|well|together|open|opens|next|\
         think|about|roughly|around|approximately|possible|it be possible|is it possible|hi|hello|\
         dear|thanks|thank you|many thanks|kindly|maybe|perhaps|actually|client|owner|also like|\
         would like|wants|wants to|a bit|still|became|become|great|nice|perfect|car|cars|beside the house|next to the house|near the house|feels|feels narrow|is narrow|too narrow|is too narrow|\
         feels too narrow|small|dark|tight|in the middle|equally|equal|half way",
    ),
];

/// The endings of Turkish nouns, without accents.
const NOUN_ENDINGS: &[&str] = &[
    "i", "u", "yi", "yu", "ni", "nu", "si", "su", "in", "un", "nin", "nun", "e", "a", "ye", "ya",
    "ne", "na", "de", "da", "te", "ta", "nde", "nda", "den", "dan", "ten", "tan", "nden", "ndan",
    "ki", "le", "la", "yle", "yla", "ler", "lar", "li", "lu", "m", "im", "um", "imiz", "umuz",
    "miz", "muz", "lik", "luk", "dir", "dur", "tir", "tur", "ydi", "ca", "ce",
];

/// The endings of Turkish verbs that keep the sense of a request.
const VERB_ENDINGS: &[&str] = &[
    "in", "un", "iniz", "unuz", "yin", "yun", "yiniz", "yunuz", "n", "er", "ir", "ur", "ar", "r",
    "sin", "sun", "elim", "alim", "yelim", "yalim", "ebilir", "abilir", "yebilir", "yabilir",
    "sene", "sana", "senize", "saniza", "mek", "mak", "meni", "mani", "mesi", "masi", "menizi",
    "manizi", "me", "ma", "yi", "ni", "ip", "up", "yip", "yup", "il", "ul", "in", "sek", "sak",
    "se", "sa", "k", "iyor", "uyor", "yor", "ecek", "acak", "yecek", "yacak", "meli", "mali",
    "ilir", "ulur", "dir", "tir", "dur", "tur", "z", "um", "im", "e", "a", "mi", "mu", "misin",
    "musun", "misiniz", "musunuz",
];

/// The endings of a Turkish request that asks not to do something.
const NEGATED: &[&str] = &[
    "me", "ma", "meyin", "mayin", "meyiniz", "mayiniz", "mesin", "masin", "meyelim", "mayalim",
];

/// `text` in lower case and without accents.
pub(super) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'İ' | 'I' | 'ı' | 'î' | 'Î' => out.push('i'),
            'ç' | 'Ç' => out.push('c'),
            'ğ' | 'Ğ' => out.push('g'),
            'ö' | 'Ö' => out.push('o'),
            'ş' | 'Ş' => out.push('s'),
            'ü' | 'Ü' | 'û' | 'Û' => out.push('u'),
            'â' | 'Â' => out.push('a'),
            '²' => out.push('2'),
            '’' | '‘' => out.push('\''),
            // The dot a decomposed letter leaves behind.
            '\u{300}'..='\u{36f}' => {}
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Whether `rest` is made of `endings` only.
fn made_of(rest: &str, endings: &[&str], depth: u8) -> bool {
    rest.is_empty()
        || (depth > 0
            && endings.iter().any(|e| {
                rest.strip_prefix(e)
                    .is_some_and(|r| made_of(r, endings, depth - 1))
            }))
}

/// The part of `word` after `stem`, whose last consonant may be soft (`mutfağı`).
fn after<'w>(word: &'w str, stem: &str) -> Option<&'w str> {
    if let Some(rest) = word.strip_prefix(stem) {
        return Some(rest);
    }
    let last = stem.chars().last()?;
    let soft = match last {
        'k' => 'g',
        'p' => 'b',
        't' => 'd',
        _ => return None,
    };
    let rest = word
        .strip_prefix(&stem[..stem.len() - last.len_utf8()])?
        .strip_prefix(soft)?;
    // It is only soft before a vowel.
    rest.starts_with(['a', 'e', 'i', 'u']).then_some(rest)
}

/// The language of a reading and how its words may end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Tongue {
    pub(super) turkish: bool,
}

impl Tongue {
    /// The ending of `word` when it is a form of `stem`.
    fn ending<'w>(self, word: &'w str, stem: &str, verb: bool) -> Option<&'w str> {
        if word == stem {
            return Some("");
        }
        if !self.turkish {
            let rest = word.strip_prefix(stem)?;
            let known: &[&str] = if verb {
                &["s", "ed", "d", "ing", "es"]
            } else {
                &["s", "'s", "s'", "es"]
            };
            return known.contains(&rest).then_some(rest);
        }
        let rest = after(word, stem)?;
        // Two letters start too many words to take every ending.
        let endings = if verb { VERB_ENDINGS } else { NOUN_ENDINGS };
        made_of(rest, endings, 5).then_some(rest)
    }
}

/// What a token is.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Kind {
    Number(f64),
    Word,
    Quote,
}

/// A word, a number or a mark of the text.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Token {
    pub(super) kind: Kind,
    /// As it was written, without what follows an apostrophe.
    pub(super) text: String,
    /// The word to compare.
    pub(super) plain: String,
    /// What was written after an apostrophe or directly after a number: `104'ü`, `2nd`.
    pub(super) tail: String,
    /// Whether a number counts a place in an order.
    pub(super) nth: bool,
}

impl Token {
    fn new(kind: Kind, text: &str) -> Self {
        Self {
            kind,
            text: text.to_owned(),
            plain: plain(text),
            tail: String::new(),
            nth: false,
        }
    }
}

const NTH_ENDINGS: &[&str] = &["inci", "nci", "uncu", "ncu", "st", "nd", "rd", "th"];

fn is_nth(tail: &str) -> bool {
    NTH_ENDINGS.iter().any(|e| tail.starts_with(e))
}

/// The number a word stands for, and whether it is an ordinal.
fn number_word(word: &str, turkish: bool) -> Option<(f64, bool)> {
    match word {
        "bucuk" if turkish => return Some((0.5, false)),
        // Percent, not "at a hundred".
        "yuzde" => return None,
        _ => {}
    }
    NUMBERS.iter().find_map(|(w, value)| {
        let w = plain(w);
        if w == "on" && !turkish {
            return None;
        }
        if word == w {
            return Some((*value, false));
        }
        if !turkish {
            return None;
        }
        let rest = after(word, &w)?;
        if is_nth(rest) {
            return Some((*value, true));
        }
        // "ondan" is "from it", so the short word takes no ending.
        (w.len() > 2 && w != "bir" && made_of(rest, NOUN_ENDINGS, 3)).then_some((*value, false))
    })
}

/// The tokens of `text`.
pub(super) fn tokens(text: &str, turkish: bool) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<Token> = Vec::new();
    let mut at = 0;
    let run = |from: usize, keep: &dyn Fn(usize) -> bool| {
        (from..chars.len()).take_while(|k| keep(*k)).count() + from
    };
    let is_word =
        |k: usize| chars[k].is_alphanumeric() || ('\u{300}'..='\u{36f}').contains(&chars[k]);
    let letters = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
    while at < chars.len() {
        let c = chars[at];
        if c.is_whitespace() {
            at += 1;
        } else if c.is_ascii_digit() {
            let end = run(at, &|k| {
                chars[k].is_ascii_digit()
                    || (matches!(chars[k], '.' | ',')
                        && chars.get(k + 1).is_some_and(char::is_ascii_digit))
            });
            let digits = letters(at, end);
            let mut token = match number(&digits) {
                Some(value) if value.is_finite() => Token::new(Kind::Number(value), &digits),
                _ => Token::new(Kind::Word, &digits),
            };
            at = end;
            let stop = run(at, &is_word);
            let tail = plain(&letters(at, stop));
            let nth = is_nth(&tail);
            if nth
                || (turkish && !tail.is_empty() && tail != "m" && made_of(&tail, NOUN_ENDINGS, 3))
            {
                token.nth = nth;
                token.tail = tail;
                at = stop;
            } else if chars.get(at) == Some(&'.') && next_word(&chars, at + 1, turkish) {
                token.nth = true;
                at += 1;
            }
            out.push(token);
        } else if is_word(at) {
            // A letter with digits is one word (D204); after the digits of a number it stops
            // before more digits (120x150).
            let glued = at > 0 && chars[at - 1].is_ascii_digit();
            let end = run(at, &|k| {
                is_word(k) && !(glued && chars[k].is_ascii_digit() && chars[at] == 'x')
            });
            let word = Token::new(Kind::Word, &letters(at, end));
            at = end;
            match (number_word(&word.plain, turkish), out.last_mut()) {
                (Some((value, nth)), Some(before)) if matches!(before.kind, Kind::Number(b) if goes_on(b, value, before)) =>
                {
                    if let Kind::Number(b) = &mut before.kind {
                        *b += value;
                    }
                    before.nth |= nth;
                    before.text.push(' ');
                    before.text.push_str(&word.text);
                }
                (Some((value, nth)), _) => out.push(Token {
                    kind: Kind::Number(value),
                    nth,
                    ..word
                }),
                _ => out.push(word),
            }
        } else if matches!(c, '"' | '“' | '”' | '«') {
            let close = run(at + 1, &|k| !matches!(chars[k], '"' | '“' | '”' | '»'));
            if close < chars.len() && close > at + 1 {
                out.push(Token::new(Kind::Quote, letters(at + 1, close).trim()));
                at = close + 1;
            } else {
                at += 1;
            }
        } else if matches!(c, '\'' | '’' | '‘') {
            let end = run(at + 1, &is_word);
            let tail = plain(&letters(at + 1, end));
            at = end;
            if let Some(last) = out.last_mut().filter(|_| !tail.is_empty()) {
                // "don't" is one word, "kitchen's" is a form of the word before.
                if !turkish && tail != "s" && last.kind == Kind::Word {
                    last.plain = format!("{}'{tail}", last.plain);
                    last.text = format!("{}'{tail}", last.text);
                    continue;
                }
                last.nth |= is_nth(&tail);
                last.tail = tail;
            }
        } else {
            out.push(Token::new(Kind::Word, &c.to_string()));
            at += 1;
        }
    }
    out
}

/// Whether `value` belongs to the number before it: "yirmi beş", "iki buçuk".
fn goes_on(before: f64, value: f64, token: &Token) -> bool {
    if value < 1.0 {
        return before.fract() == 0.0;
    }
    let round = |tens: f64| before >= tens && before % tens == 0.0 && value < tens;
    !token.nth
        && !token.text.starts_with(|c: char| c.is_ascii_digit())
        && (round(10.0) || round(100.0))
}

/// Whether a storey or a room comes after the point of `2. kat`, not a new sentence.
fn next_word(chars: &[char], from: usize, turkish: bool) -> bool {
    let word: String = chars[from.min(chars.len())..]
        .iter()
        .skip_while(|c| **c == ' ')
        .take_while(|c| c.is_alphanumeric())
        .collect();
    turkish
        && !word.is_empty()
        && (word.starts_with(char::is_lowercase) || plain(&word).starts_with("kat"))
}

/// The end of a Turkish noun says what it is to the verb.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Case {
    pub(super) plural: bool,
    /// `salona`, `metreye`: where to.
    pub(super) to: bool,
    /// `metreden`: where from, or more or less than that.
    pub(super) from: bool,
    /// `katta`, `kattaki`: where.
    pub(super) at: bool,
    /// `binayı`: this one, not any one.
    pub(super) object: bool,
    /// `mutfakla`: together with.
    pub(super) with: bool,
    /// `büyütüp`: another request follows.
    pub(super) joins: bool,
}

fn case(ending: &str, turkish: bool, verb: bool) -> Case {
    if !turkish {
        return Case {
            plural: matches!(ending, "s" | "es" | "s'"),
            ..Case::default()
        };
    }
    let ends = |list: &[&str]| list.iter().any(|e| ending.ends_with(e));
    Case {
        plural: ending.contains("lar") || ending.contains("ler"),
        from: ends(&["den", "dan", "ten", "tan"]),
        to: ends(&["e", "a"]) && !ends(&["de", "da", "te", "ta", "le", "la", "ce", "ca"]),
        at: ends(&["de", "da", "te", "ta", "ki"]),
        object: ends(&["i", "u"]) && !["li", "lu", "ki", "si", "su"].contains(&ending),
        with: ends(&["le", "la"]),
        joins: verb && ends(&["ip", "up"]),
    }
}

/// A meaning in the sentence, or a word without one.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Mean {
    Lex(Lex),
    Number(f64),
    Quote(String),
    /// A name of the document: its place in the list of names.
    Name(usize),
    Unknown,
    /// The end of a sentence.
    Stop,
}

/// A piece of the sentence with its meaning.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Item {
    pub(super) mean: Mean,
    pub(super) text: String,
    pub(super) case: Case,
    pub(super) nth: bool,
}

impl Item {
    pub(super) fn is(&self, lex: Lex) -> bool {
        self.mean == Mean::Lex(lex)
    }
}

struct Phrase {
    lex: Lex,
    words: Vec<String>,
}

fn table(turkish: bool) -> &'static [Phrase] {
    static TABLES: OnceLock<[Vec<Phrase>; 2]> = OnceLock::new();
    let tables = TABLES.get_or_init(|| {
        [ENGLISH, TURKISH].map(|rows| {
            rows.iter()
                .chain(COMMON)
                .flat_map(|(lex, list)| {
                    list.split('|').map(|phrase| Phrase {
                        lex: *lex,
                        words: phrase.split(' ').map(plain).collect(),
                    })
                })
                .collect()
        })
    });
    &tables[usize::from(turkish)]
}

/// A name of the document cut into words.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Name {
    tokens: Vec<Token>,
    /// Whether it is a word people use for other things as well, such as a room `Hol`.
    common: bool,
}

impl Name {
    pub(super) fn new(text: &str, turkish: bool) -> Self {
        let tokens = tokens(text, turkish);
        let common = tokens.len() == 1
            && matches!(tokens[0].kind, Kind::Word)
            && !tokens[0].plain.contains(|c: char| c.is_ascii_digit());
        Self { tokens, common }
    }
}

/// The ending of the last word when the name stands at the start of `tokens`.
fn name_at(tongue: Tongue, tokens: &[Token], name: &Name) -> Option<String> {
    if name.tokens.is_empty() || tokens.len() < name.tokens.len() {
        return None;
    }
    let mut ending = String::new();
    for (token, wanted) in tokens.iter().zip(&name.tokens) {
        ending = match (&token.kind, &wanted.kind) {
            (Kind::Number(a), Kind::Number(b))
                if (a - b).abs() < 1e-9 && token.nth == wanted.nth =>
            {
                token.tail.clone()
            }
            (Kind::Word, Kind::Word) => {
                let form = |stem: &str| tongue.ending(&token.plain, stem, false);
                // `Yatak odası` is `yatak odasında`, and `Yatak oda` in `yatak odaları`.
                let rest = form(&wanted.plain)?;
                if token.tail.is_empty() {
                    rest.to_owned()
                } else {
                    token.tail.clone()
                }
            }
            _ => return None,
        };
    }
    // The 2 of "yatak odası 2 m genişlesin" is no part of the name `Yatak odası 2`.
    let count = name.tokens.len();
    let measured = matches!(name.tokens[count - 1].kind, Kind::Number(_))
        && phrase_at(tongue, &tokens[count..]).is_some_and(|(lex, ..)| matches!(lex, Lex::Unit(_)));
    (!measured).then_some(ending)
}

/// The phrase of the table at the start of `tokens`: its meaning, how many words it takes and
/// the ending of the last one. The longest one counts.
fn phrase_at(tongue: Tongue, tokens: &[Token]) -> Option<(Lex, usize, String)> {
    let mut best: Option<(usize, usize, Lex, String)> = None;
    for phrase in table(tongue.turkish) {
        let count = phrase.words.len();
        if tokens.len() < count {
            continue;
        }
        let verb = matches!(phrase.lex, Lex::Do(_));
        // What a mark or a word without a sense of its own ends with says nothing.
        let fixed = matches!(
            phrase.lex,
            Lex::Filler | Lex::And | Lex::Then | Lex::More | Lex::It
        );
        let mut ending = Some(String::new());
        for (token, word) in tokens.iter().zip(&phrase.words) {
            let rest = match token.kind {
                // "ikiye böl", "en üst": a number word can be part of a phrase.
                Kind::Number(_) | Kind::Word if token.plain == *word => Some(""),
                Kind::Word if !fixed => tongue.ending(&token.plain, word, verb),
                _ => None,
            };
            ending = rest.map(|r| {
                if token.tail.is_empty() {
                    r.to_owned()
                } else {
                    token.tail.clone()
                }
            });
            if ending.is_none() {
                break;
            }
        }
        let Some(ending) = ending else { continue };
        if verb && tongue.turkish && NEGATED.contains(&ending.as_str()) {
            continue;
        }
        let long: usize = phrase.words.iter().map(String::len).sum();
        if best
            .as_ref()
            .is_none_or(|(c, l, ..)| (count, long) > (*c, *l))
        {
            best = Some((count, long, phrase.lex, ending));
        }
    }
    best.map(|(count, _, lex, ending)| (lex, count, ending))
}

/// The meanings of `text`, read as Turkish or English, with the `names` of the document.
pub(super) fn read(text: &str, turkish: bool, names: &[Name]) -> Vec<Item> {
    let tongue = Tongue { turkish };
    let tokens = tokens(text, turkish);
    let mut out: Vec<Item> = Vec::new();
    let mut at = 0;
    while let Some(token) = tokens.get(at) {
        let here = &tokens[at..];
        let name = names
            .iter()
            .enumerate()
            .filter_map(|(k, n)| Some((n.tokens.len(), k, name_at(tongue, here, n)?)))
            .max_by_key(|(count, k, _)| (*count, usize::MAX - k));
        let phrase = phrase_at(tongue, here);
        let named = name.filter(|(count, k, _)| match &phrase {
            // A name wins over a word unless the word is what the sentence is about.
            Some((lex, taken, _)) => {
                count > taken
                    || (count == taken && (!names[*k].common || matches!(lex, Lex::Use(_))))
            }
            None => true,
        });
        let join = |count: usize| {
            here[..count]
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut push = |mean: Mean, count: usize, case: Case| {
            out.push(Item {
                mean,
                text: join(count),
                case,
                nth: token.nth,
            });
            at += count;
        };
        if let Some((count, k, ending)) = named {
            push(Mean::Name(k), count, case(&ending, turkish, false));
        } else if let Some((lex, count, ending)) = phrase {
            // A word for a number stays one where only a filler would take it.
            if let (Kind::Number(value), 1, Lex::Filler) = (&token.kind, count, lex) {
                push(Mean::Number(*value), 1, Case::default());
            } else {
                push(
                    Mean::Lex(lex),
                    count,
                    case(&ending, turkish, matches!(lex, Lex::Do(_))),
                );
            }
        } else {
            match &token.kind {
                Kind::Number(value) => {
                    push(Mean::Number(*value), 1, case(&token.tail, turkish, false));
                }
                Kind::Quote => push(Mean::Quote(token.text.clone()), 1, Case::default()),
                Kind::Word if matches!(token.plain.as_str(), "." | "!" | "?") => {
                    push(Mean::Stop, 1, Case::default());
                }
                Kind::Word => push(Mean::Unknown, 1, Case::default()),
            }
        }
    }
    out
}

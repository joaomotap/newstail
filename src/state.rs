use crate::feed::Item;
#[derive(Clone, Debug)]
pub struct State {
    pub items: Vec<Item>,
    pub selected: usize,
    pub following: bool,
    pub top: usize,
    pub reader: Option<Reader>,
    pub generation: u64,
    pub rows: u16,
    pub message: Option<String>,
    pub failure: Option<String>,
    pub refreshing: bool,
    pub updated: Option<String>,
    pub has_sources: bool,
    pub keywords: Vec<String>,
}
#[derive(Clone, Debug, Default)]
pub struct Reader {
    pub item: Item,
    pub body: String,
    pub attribution: String,
    pub loading: bool,
    pub offset: usize,
    pub line_count: usize,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Enter,
    Escape,
    Open,
    Click(usize),
    Refresh,
    Quit,
    Article(u64, String),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Refresh,
    Quit,
    Open(String),
    Read(u64, Item),
}

impl Default for State {
    fn default() -> Self {
        Self {
            items: vec![],
            selected: 0,
            following: true,
            top: 0,
            reader: None,
            generation: 0,
            rows: 24,
            message: None,
            failure: None,
            refreshing: false,
            updated: None,
            has_sources: false,
            keywords: vec![],
        }
    }
}
impl State {
    pub fn replace(&mut self, items: Vec<Item>) {
        let key = self.items.get(self.selected).map(Item::key);
        self.items = items;
        if self.following {
            self.selected = self.items.len().saturating_sub(1);
        } else if let Some(index) =
            key.and_then(|key| self.items.iter().position(|x| x.key() == key))
        {
            self.top = (self.top + index).saturating_sub(self.selected);
            self.selected = index;
        } else {
            self.selected = 0;
        }
        self.adjust_top();
    }

    pub fn visible(&self, height: usize) -> std::ops::Range<usize> {
        if height == 0 {
            return 0..0;
        }
        let last = self.items.len().saturating_sub(height);
        let start = if self.following {
            last
        } else {
            self.top
                .max(self.selected.saturating_sub(height - 1))
                .min(self.selected)
                .min(last)
        };
        start..(start + height).min(self.items.len())
    }

    fn height(&self) -> usize {
        if self.rows < 5 {
            0
        } else {
            usize::from(self.rows) - 3
        }
    }
    fn adjust_top(&mut self) {
        if self.reader.is_none() && self.height() > 0 {
            self.top = self.visible(self.height()).start;
        }
    }

    pub fn layout(&mut self, rows: u16, line_count: usize) {
        self.rows = rows;
        if rows < 5 {
            return;
        }
        if let Some(reader) = &mut self.reader {
            reader.line_count = line_count;
            reader.offset = reader
                .offset
                .min(line_count.saturating_sub(usize::from(rows) - 4));
        } else {
            self.adjust_top();
        }
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        if let Event::Article(id, body) = event {
            if id == self.generation
                && let Some(reader) = &mut self.reader
                && reader.loading
            {
                reader.loading = false;
                if !body.is_empty() {
                    reader.body = body;
                    reader.attribution = "From the publisher".into();
                    reader.offset = 0;
                }
            }
            return vec![];
        }
        self.message = None;
        match event {
            Event::Refresh => return vec![Effect::Refresh],
            Event::Quit => return vec![Effect::Quit],
            Event::Open => return self.open(),
            _ => (),
        }
        if let Some(reader) = &mut self.reader {
            if event == Event::Escape {
                self.reader = None;
                self.following = self.selected + 1 == self.items.len();
                self.adjust_top();
            } else {
                let page = usize::from(self.rows).saturating_sub(4).max(1);
                reader.offset = navigate(
                    event,
                    reader.offset,
                    page,
                    reader.line_count.saturating_sub(page),
                );
            }
            return vec![];
        }
        let Some(last) = self.items.len().checked_sub(1) else {
            if event == Event::End {
                self.following = true;
            }
            return vec![];
        };
        match event {
            Event::Enter => {
                self.following = false;
                self.generation += 1;
                let item = self.items[self.selected].clone();
                let (attribution, body, loading) = crate::article::initial(&item);
                self.reader = Some(Reader {
                    item: item.clone(),
                    body,
                    attribution: attribution.into(),
                    loading,
                    ..Reader::default()
                });
                if loading {
                    return vec![Effect::Read(self.generation, item)];
                }
            }
            Event::Click(i) if i <= last => {
                self.selected = i;
                self.following = i == last;
                self.adjust_top();
                return self.open();
            }
            Event::Up
            | Event::Down
            | Event::PageUp
            | Event::PageDown
            | Event::Home
            | Event::End => {
                let page = self.visible(self.height()).len().saturating_sub(1).max(1);
                self.selected = navigate(event, self.selected, page, last);
                self.following = self.selected == last;
                self.adjust_top();
            }
            _ => (),
        }
        vec![]
    }

    fn open(&mut self) -> Vec<Effect> {
        let Some(item) = self
            .reader
            .as_ref()
            .map(|r| &r.item)
            .or_else(|| self.items.get(self.selected))
        else {
            return vec![];
        };
        if let Some(url) = crate::article::browser_url(item) {
            vec![Effect::Open(url.into())]
        } else {
            self.message = Some("This entry has no browser link.".into());
            vec![]
        }
    }
}

fn navigate(event: Event, index: usize, page: usize, last: usize) -> usize {
    match event {
        Event::Up => index.saturating_sub(1),
        Event::Down => index.saturating_add(1).min(last),
        Event::PageUp => index.saturating_sub(page),
        Event::PageDown => index.saturating_add(page).min(last),
        Event::Home => 0,
        Event::End => last,
        _ => index,
    }
}

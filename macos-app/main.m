#import <Cocoa/Cocoa.h>

static NSColor *wfxBlack(void) {
    return [NSColor colorWithDeviceRed:0.0 green:0.0 blue:0.0 alpha:1.0];
}
static NSColor *wfxSurface(void) {
    return [NSColor colorWithDeviceRed:0.012 green:0.035 blue:0.016 alpha:1.0];
}
static NSColor *wfxGreen(void) {
    return [NSColor colorWithDeviceRed:0.0 green:1.0 blue:0.255 alpha:1.0];
}
static NSColor *wfxDimGreen(void) {
    return [NSColor colorWithDeviceRed:0.0 green:0.72 blue:0.19 alpha:1.0];
}
static NSColor *wfxMutedGreen(void) {
    return [NSColor colorWithDeviceRed:0.0 green:0.56 blue:0.16 alpha:1.0];
}
static NSColor *wfxBorder(void) {
    return [NSColor colorWithDeviceRed:0.0 green:1.0 blue:0.255 alpha:0.38];
}
static NSColor *wfxTrack(void) {
    return [NSColor colorWithDeviceRed:0.02 green:0.09 blue:0.035 alpha:1.0];
}
static CGColorRef wfxCG(NSColor *c) {
    CGColorRef cg = CGColorCreateGenericRGB(c.redComponent, c.greenComponent, c.blueComponent, c.alphaComponent);
    return (CGColorRef)CFAutorelease(cg);
}

static NSString *wfxFormatBytes(unsigned long long bytes) {
    NSArray<NSString *> *units = @[@"B", @"KB", @"MB", @"GB", @"TB"];
    double val = (double)bytes;
    NSUInteger u = 0;
    while (val >= 1000.0 && u < units.count - 1) {
        val /= 1000.0;
        u++;
    }
    if (u == 0) return [NSString stringWithFormat:@"%llu B", bytes];
    return [NSString stringWithFormat:@"%.2f %@", val, units[u]];
}

static NSString *wfxFormatDuration(NSTimeInterval secs) {
    NSInteger s = (NSInteger)MAX(0.0, secs);
    NSInteger h = s / 3600;
    NSInteger m = (s % 3600) / 60;
    NSInteger r = s % 60;
    if (h > 0) return [NSString stringWithFormat:@"%ld:%02ld:%02ld", (long)h, (long)m, (long)r];
    return [NSString stringWithFormat:@"%02ld:%02ld", (long)m, (long)r];
}

static NSFont *wfxMono(CGFloat size) {
    NSFont *f = [NSFont userFixedPitchFontOfSize:size];
    return f ?: [NSFont systemFontOfSize:size];
}

static NSFont *wfxMonoDigits(CGFloat size) {
    if (@available(macOS 10.11, *)) {
        return [NSFont monospacedDigitSystemFontOfSize:size weight:NSFontWeightRegular];
    }
    return wfxMono(size);
}

@interface WFXPaddedTextFieldCell : NSTextFieldCell
@end

@implementation WFXPaddedTextFieldCell
- (NSRect)adjustedRect:(NSRect)rect {
    return NSInsetRect(rect, 8.0, 4.0);
}
- (NSRect)drawingRectForBounds:(NSRect)rect {
    return [super drawingRectForBounds:[self adjustedRect:rect]];
}
- (NSRect)titleRectForBounds:(NSRect)rect {
    return [super titleRectForBounds:[self adjustedRect:rect]];
}
- (NSRect)editRectForBounds:(NSRect)rect {
    return [self adjustedRect:rect];
}
- (void)editWithFrame:(NSRect)rect inView:(NSView *)controlView editor:(NSText *)textObj delegate:(id)delegate event:(NSEvent *)event {
    [super editWithFrame:[self adjustedRect:rect] inView:controlView editor:textObj delegate:delegate event:event];
}
- (void)selectWithFrame:(NSRect)rect inView:(NSView *)controlView editor:(NSText *)textObj delegate:(id)delegate start:(NSInteger)selStart length:(NSInteger)selLength {
    [super selectWithFrame:[self adjustedRect:rect] inView:controlView editor:textObj delegate:delegate start:selStart length:selLength];
}
@end

@interface WFXProgressBar : NSView
@property (nonatomic) double fraction;
@end

@implementation WFXProgressBar {
    NSGradient *_gradient;
}
- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (!self) return nil;
    _gradient = [[NSGradient alloc]
        initWithStartingColor:[NSColor colorWithDeviceRed:0.22 green:1.0 blue:0.42 alpha:1.0]
                  endingColor:[NSColor colorWithDeviceRed:0.0 green:0.78 blue:0.20 alpha:1.0]];
    return self;
}
- (void)setFraction:(double)fraction {
    double clamped = MAX(0.0, MIN(1.0, fraction));
    if (fabs(clamped - _fraction) < 0.0005 && clamped > 0.0 && clamped < 1.0) return;
    _fraction = clamped;
    [self setNeedsDisplay:YES];
}
- (void)drawRect:(NSRect)dirtyRect {
    NSRect rect = NSInsetRect(self.bounds, 0.5, 0.5);
    CGFloat radius = rect.size.height / 2.0;
    NSBezierPath *path = [NSBezierPath bezierPathWithRoundedRect:rect xRadius:radius yRadius:radius];
    [wfxTrack() setFill];
    [path fill];

    if (_fraction > 0.0) {
        [NSGraphicsContext saveGraphicsState];
        [path addClip];
        NSRect fill = rect;
        fill.size.width = MAX(2.0, rect.size.width * _fraction);
        [_gradient drawInRect:fill angle:-90.0];
        [NSGraphicsContext restoreGraphicsState];
    }

    [wfxBorder() setStroke];
    [path setLineWidth:1.0];
    [path stroke];
}
@end

@interface WFXCheckbox : NSButton
@end

@implementation WFXCheckbox
- (instancetype)initWithFrame:(NSRect)frame title:(NSString *)title {
    self = [super initWithFrame:frame];
    if (!self) return nil;
    self.buttonType = NSButtonTypeSwitch;
    self.bordered = NO;
    self.title = title;
    self.font = [NSFont systemFontOfSize:12];
    return self;
}
- (void)setState:(NSControlStateValue)state {
    [super setState:state];
    [self setNeedsDisplay:YES];
}
- (void)setEnabled:(BOOL)enabled {
    [super setEnabled:enabled];
    [self setNeedsDisplay:YES];
}
- (void)drawRect:(NSRect)dirtyRect {
    BOOL checked = (self.state == NSControlStateValueOn);
    BOOL enabled = self.isEnabled;
    CGFloat boxSize = 15.0;
    NSRect box = NSMakeRect(1.0, floor((self.bounds.size.height - boxSize) / 2.0), boxSize, boxSize);
    NSBezierPath *path = [NSBezierPath bezierPathWithRoundedRect:box xRadius:3.5 yRadius:3.5];

    if (checked) {
        [(enabled ? wfxGreen() : wfxMutedGreen()) setFill];
        [path fill];
        NSBezierPath *check = [NSBezierPath bezierPath];
        check.lineWidth = 2.0;
        check.lineCapStyle = NSLineCapStyleRound;
        check.lineJoinStyle = NSLineJoinStyleRound;
        [check moveToPoint:NSMakePoint(box.origin.x + 3.5, box.origin.y + 8.0)];
        [check lineToPoint:NSMakePoint(box.origin.x + 6.5, box.origin.y + 11.2)];
        [check lineToPoint:NSMakePoint(box.origin.x + 11.8, box.origin.y + 4.3)];
        [wfxBlack() setStroke];
        [check stroke];
    } else {
        [wfxSurface() setFill];
        [path fill];
        [(enabled ? [wfxGreen() colorWithAlphaComponent:0.78] : wfxMutedGreen()) setStroke];
        path.lineWidth = 1.4;
        [path stroke];
    }

    NSColor *textColor = enabled ? wfxGreen() : wfxMutedGreen();
    NSDictionary *attrs = @{
        NSForegroundColorAttributeName: textColor,
        NSFontAttributeName: self.font ?: [NSFont systemFontOfSize:12]
    };
    NSSize textSize = [self.title sizeWithAttributes:attrs];
    CGFloat textY = floor((self.bounds.size.height - textSize.height) / 2.0);
    [self.title drawAtPoint:NSMakePoint(boxSize + 9.0, textY) withAttributes:attrs];
}
@end

@interface WFXButton : NSButton
@property (nonatomic) BOOL primaryStyle;
@end

@implementation WFXButton
- (instancetype)initWithFrame:(NSRect)frame title:(NSString *)title primary:(BOOL)primary {
    self = [super initWithFrame:frame];
    if (!self) return nil;
    _primaryStyle = primary;
    [self setBordered:NO];
    [self setWantsLayer:YES];
    [self.layer setCornerRadius:6.0];
    [self.layer setBorderWidth:1.0];
    [self setTitle:title];
    return self;
}
- (void)updateStyle {
    BOOL en = self.isEnabled;
    BOOL hi = en && self.isHighlighted;
    NSColor *bg = wfxSurface();
    if (hi) {
        bg = wfxMutedGreen();
    } else if (_primaryStyle && en) {
        bg = [NSColor colorWithDeviceRed:0.0 green:0.18 blue:0.05 alpha:1.0];
    }
    NSColor *fg = en ? wfxGreen() : wfxMutedGreen();
    [self.layer setBackgroundColor:wfxCG(bg)];
    [self.layer setBorderColor:wfxCG([fg colorWithAlphaComponent:en ? (_primaryStyle ? 0.9 : 0.6) : 0.35])];

    NSMutableParagraphStyle *p = [[NSMutableParagraphStyle alloc] init];
    p.alignment = NSTextAlignmentCenter;
    NSFont *font = _primaryStyle ? [NSFont boldSystemFontOfSize:13] : [NSFont systemFontOfSize:12];
    [super setAttributedTitle:[[NSAttributedString alloc] initWithString:(self.title ?: @"")
                                                              attributes:@{
        NSForegroundColorAttributeName: fg,
        NSFontAttributeName: font,
        NSParagraphStyleAttributeName: p
    }]];
}
- (void)setTitle:(NSString *)title { [super setTitle:title]; [self updateStyle]; }
- (void)setEnabled:(BOOL)enabled { [super setEnabled:enabled]; [self updateStyle]; }
- (void)highlight:(BOOL)flag { [super highlight:flag]; [self updateStyle]; }
- (void)drawRect:(NSRect)dirtyRect {
    NSAttributedString *t = self.attributedTitle;
    NSSize s = t.size;
    [t drawInRect:NSMakeRect(0, floor((self.bounds.size.height - s.height) / 2.0), self.bounds.size.width, s.height)];
}
@end

static NSTextField *wfxLabel(NSString *text, CGFloat size, NSColor *color, BOOL bold, NSTextAlignment align) {
    NSTextField *tf = [[NSTextField alloc] initWithFrame:NSZeroRect];
    tf.stringValue = text;
    tf.editable = NO;
    tf.selectable = NO;
    tf.bezeled = NO;
    tf.drawsBackground = NO;
    tf.textColor = color;
    tf.font = bold ? [NSFont boldSystemFontOfSize:size] : [NSFont systemFontOfSize:size];
    tf.alignment = align;
    tf.lineBreakMode = NSLineBreakByTruncatingTail;
    return tf;
}

typedef NS_ENUM(NSInteger, WFXMode) {
    WFXModeDryRun = 0,
    WFXModeWrite = 1,
    WFXModeEject = 2,
};

@interface AppController : NSObject <NSApplicationDelegate, NSWindowDelegate>
@end

@implementation AppController {
    NSWindow *_window;
    NSTextField *_isoField;
    NSPopUpButton *_diskPopup;
    NSMutableArray<NSString *> *_diskIDs;
    NSSegmentedControl *_fsControl;
    WFXCheckbox *_patchCheck;
    WFXCheckbox *_bypassMSACheck;
    WFXCheckbox *_telemetryCheck;
    WFXCheckbox *_skipOOBECheck;
    WFXCheckbox *_unlockEditionsCheck;
    WFXCheckbox *_ejectWhenDoneCheck;
    WFXCheckbox *_keepAwakeCheck;
    WFXButton *_chooseBtn;
    WFXButton *_refreshBtn;
    WFXButton *_inspectBtn;
    WFXButton *_ejectBtn;
    WFXButton *_startBtn;
    NSTextView *_logView;

    NSTextField *_fileLabel;
    NSTextField *_fileStatsLabel;
    WFXProgressBar *_fileBar;
    NSTextField *_overallMetaLabel;
    NSTextField *_timerLabel;
    NSTextField *_overallPctLabel;
    WFXProgressBar *_overallBar;

    NSTask *_activeTask;
    NSTimer *_elapsedTimer;
    id<NSObject> _sleepActivity;
    CFAbsoluteTime _startTime;
    BOOL _running;
    BOOL _didEject;
    NSUInteger _logLineCount;
}

- (NSString *)enginePath {
    NSString *selfPath = [[NSBundle.mainBundle.executablePath stringByResolvingSymlinksInPath] lowercaseString];
    NSString *execDir = [NSBundle.mainBundle.executablePath stringByDeletingLastPathComponent];
    NSString *bundled = [execDir stringByAppendingPathComponent:@"winforgex-engine"];
    NSString *resolved = [[bundled stringByResolvingSymlinksInPath] lowercaseString];
    if ([NSFileManager.defaultManager isExecutableFileAtPath:bundled] && ![resolved isEqualToString:selfPath]) {
        return bundled;
    }
    return nil;
}

- (void)applicationDidFinishLaunching:(NSNotification *)note {
    [self buildMenu];
    [self buildWindow];
    [self refreshDisks:nil];
    [_window center];
    [_window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)sender {
    return YES;
}

- (BOOL)applicationSupportsSecureRestorableState:(NSApplication *)app {
    return NO;
}

- (void)applicationWillTerminate:(NSNotification *)note {
    [self endSleepAssertionLog:NO];
    [self stopActiveTask];
}

- (void)buildMenu {
    NSMenu *bar = [[NSMenu alloc] init];
    NSMenuItem *appItem = [[NSMenuItem alloc] init];
    NSMenu *appMenu = [[NSMenu alloc] init];
    [appMenu addItemWithTitle:@"About WinForgeX" action:@selector(showAbout:) keyEquivalent:@""];
    [appMenu addItem:NSMenuItem.separatorItem];
    [appMenu addItemWithTitle:@"Quit WinForgeX" action:@selector(terminate:) keyEquivalent:@"q"];
    appItem.submenu = appMenu;
    [bar addItem:appItem];

    NSMenuItem *editItem = [[NSMenuItem alloc] init];
    NSMenu *editMenu = [[NSMenu alloc] initWithTitle:@"Edit"];
    [editMenu addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
    [editMenu addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
    [editMenu addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
    editItem.submenu = editMenu;
    [bar addItem:editItem];

    NSApp.mainMenu = bar;
}

- (void)buildWindow {
    NSRect frame = NSMakeRect(0, 0, 448, 808);
    _window = [[NSWindow alloc] initWithContentRect:frame
                                          styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable
                                            backing:NSBackingStoreBuffered
                                              defer:NO];
    _window.title = @"WinForgeX";
    _window.delegate = self;
    _window.backgroundColor = wfxBlack();
    _window.movableByWindowBackground = YES;
    _window.titlebarAppearsTransparent = YES;
    _window.styleMask |= NSWindowStyleMaskFullSizeContentView;
    if (@available(macOS 10.14, *)) {
        _window.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    }

    NSView *root = [[NSView alloc] initWithFrame:frame];
    root.wantsLayer = YES;
    root.layer.backgroundColor = wfxCG(wfxBlack());
    _window.contentView = root;

    CGFloat pad = 20.0;
    CGFloat w = frame.size.width - pad * 2.0;

    // Header row (y = 732..776)
    NSImageView *iconView = [[NSImageView alloc] initWithFrame:NSMakeRect(pad, 732, 44, 44)];
    iconView.image = NSApp.applicationIconImage;
    iconView.imageScaling = NSImageScaleProportionallyUpOrDown;
    [root addSubview:iconView];

    NSTextField *titleLbl = wfxLabel(@"WinForgeX", 20, wfxGreen(), YES, NSTextAlignmentLeft);
    titleLbl.frame = NSMakeRect(pad + 54, 752, w - 54, 24);
    [root addSubview:titleLbl];

    NSTextField *subLbl = wfxLabel(@"Offline · Pure Rust Core · Zero Telemetry", 11, wfxMutedGreen(), NO, NSTextAlignmentLeft);
    subLbl.frame = NSMakeRect(pad + 54, 735, w - 54, 16);
    [root addSubview:subLbl];

    // Windows Image (label y = 700..718, input y = 666..694)
    NSTextField *isoLbl = wfxLabel(@"Windows Image", 12, wfxGreen(), YES, NSTextAlignmentLeft);
    isoLbl.frame = NSMakeRect(pad, 700, w, 18);
    [root addSubview:isoLbl];

    _isoField = [[NSTextField alloc] initWithFrame:NSMakeRect(pad, 666, w - 92, 28)];
    WFXPaddedTextFieldCell *paddedCell = [[WFXPaddedTextFieldCell alloc] initTextCell:@""];
    paddedCell.editable = YES;
    paddedCell.selectable = YES;
    paddedCell.scrollable = YES;
    paddedCell.wraps = NO;
    paddedCell.usesSingleLineMode = YES;
    paddedCell.lineBreakMode = NSLineBreakByTruncatingMiddle;
    paddedCell.drawsBackground = YES;
    paddedCell.backgroundColor = wfxSurface();
    paddedCell.textColor = wfxGreen();
    paddedCell.font = wfxMono(11.5);
    _isoField.cell = paddedCell;
    _isoField.bezeled = NO;
    _isoField.focusRingType = NSFocusRingTypeNone;
    _isoField.wantsLayer = YES;
    _isoField.layer.cornerRadius = 6.0;
    _isoField.layer.borderWidth = 1.0;
    _isoField.layer.borderColor = wfxCG(wfxBorder());
    _isoField.layer.backgroundColor = wfxCG(wfxSurface());
    _isoField.placeholderAttributedString = [[NSAttributedString alloc]
        initWithString:@"/path/to/Windows.iso or folder"
            attributes:@{NSForegroundColorAttributeName: wfxMutedGreen(), NSFontAttributeName: wfxMono(11.5)}];
    [root addSubview:_isoField];

    _chooseBtn = [[WFXButton alloc] initWithFrame:NSMakeRect(pad + w - 84, 666, 84, 28) title:@"Choose..." primary:NO];
    _chooseBtn.target = self;
    _chooseBtn.action = @selector(chooseISO:);
    [root addSubview:_chooseBtn];

    // Target Device (label y = 634..652, popup y = 600..628)
    NSTextField *diskLbl = wfxLabel(@"Target Device (External USB Only)", 12, wfxGreen(), YES, NSTextAlignmentLeft);
    diskLbl.frame = NSMakeRect(pad, 634, w, 18);
    [root addSubview:diskLbl];

    NSView *diskWrap = [[NSView alloc] initWithFrame:NSMakeRect(pad, 600, w - 92, 28)];
    diskWrap.wantsLayer = YES;
    diskWrap.layer.cornerRadius = 6.0;
    diskWrap.layer.borderWidth = 1.0;
    diskWrap.layer.borderColor = wfxCG(wfxBorder());
    diskWrap.layer.backgroundColor = wfxCG(wfxSurface());
    [root addSubview:diskWrap];

    _diskIDs = [NSMutableArray array];
    _diskPopup = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(4, 2, w - 100, 24) pullsDown:NO];
    _diskPopup.bordered = NO;
    _diskPopup.font = [NSFont systemFontOfSize:12];
    if (@available(macOS 10.14, *)) {
        _diskPopup.contentTintColor = wfxGreen();
    }
    [diskWrap addSubview:_diskPopup];

    _refreshBtn = [[WFXButton alloc] initWithFrame:NSMakeRect(pad + w - 84, 600, 84, 28) title:@"Refresh" primary:NO];
    _refreshBtn.target = self;
    _refreshBtn.action = @selector(refreshDisks:);
    [root addSubview:_refreshBtn];

    // File System (label y = 568..586, control y = 536..562)
    NSTextField *fsLbl = wfxLabel(@"File System", 12, wfxGreen(), YES, NSTextAlignmentLeft);
    fsLbl.frame = NSMakeRect(pad, 568, w, 18);
    [root addSubview:fsLbl];

    _fsControl = [NSSegmentedControl segmentedControlWithLabels:@[@"FAT32  (Auto-split >4 GB)", @"ExFAT"]
                                                  trackingMode:NSSegmentSwitchTrackingSelectOne
                                                        target:nil
                                                        action:nil];
    _fsControl.frame = NSMakeRect(pad, 536, w, 26);
    _fsControl.selectedSegment = 0;
    if (@available(macOS 10.12.2, *)) {
        _fsControl.selectedSegmentBezelColor = wfxMutedGreen();
    }
    [root addSubview:_fsControl];

    // Windows installer options (label y = 504..522, boxes y = 478..382)
    NSTextField *optLbl = wfxLabel(@"Options", 12, wfxGreen(), YES, NSTextAlignmentLeft);
    optLbl.frame = NSMakeRect(pad, 504, w, 18);
    [root addSubview:optLbl];

    _patchCheck = [[WFXCheckbox alloc] initWithFrame:NSMakeRect(pad, 478, w, 20)
                                               title:@"Patch Windows 11 requirements (TPM / RAM / Secure Boot)"];
    [root addSubview:_patchCheck];

    _bypassMSACheck = [[WFXCheckbox alloc] initWithFrame:NSMakeRect(pad, 454, w, 20)
                                                   title:@"Bypass Microsoft account (offline local account)"];
    [root addSubview:_bypassMSACheck];

    _telemetryCheck = [[WFXCheckbox alloc] initWithFrame:NSMakeRect(pad, 430, w, 20)
                                                   title:@"Disable telemetry & tracking prompts"];
    [root addSubview:_telemetryCheck];

    _skipOOBECheck = [[WFXCheckbox alloc] initWithFrame:NSMakeRect(pad, 406, w, 20)
                                                  title:@"Skip Wi-Fi, EULA & OOBE setup screens"];
    [root addSubview:_skipOOBECheck];

    _unlockEditionsCheck = [[WFXCheckbox alloc] initWithFrame:NSMakeRect(pad, 382, w, 20)
                                                        title:@"Unlock all Windows editions (sources/ei.cfg)"];
    [root addSubview:_unlockEditionsCheck];

    // Mac / app behavior section (separate from Windows options)
    NSView *divider = [[NSView alloc] initWithFrame:NSMakeRect(pad, 372, w, 1)];
    divider.wantsLayer = YES;
    divider.layer.backgroundColor = wfxCG([wfxGreen() colorWithAlphaComponent:0.22]);
    [root addSubview:divider];

    NSTextField *macLbl = wfxLabel(@"Mac", 12, wfxGreen(), YES, NSTextAlignmentLeft);
    macLbl.frame = NSMakeRect(pad, 348, w, 18);
    [root addSubview:macLbl];

    _ejectWhenDoneCheck = [[WFXCheckbox alloc] initWithFrame:NSMakeRect(pad, 324, w, 20)
                                                       title:@"Eject USB drive when finished"];
    [root addSubview:_ejectWhenDoneCheck];

    _keepAwakeCheck = [[WFXCheckbox alloc] initWithFrame:NSMakeRect(pad, 300, w, 20)
                                                   title:@"Prevent Mac from sleeping while writing"];
    _keepAwakeCheck.state = NSControlStateValueOn;
    [root addSubview:_keepAwakeCheck];

    // Log console (y = 154..284, height 130)
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(pad, 154, w, 130)];
    scroll.hasVerticalScroller = YES;
    scroll.autohidesScrollers = YES;
    scroll.drawsBackground = YES;
    scroll.backgroundColor = wfxSurface();
    scroll.wantsLayer = YES;
    scroll.layer.cornerRadius = 8.0;
    scroll.layer.borderWidth = 1.0;
    scroll.layer.borderColor = wfxCG(wfxBorder());
    scroll.layer.backgroundColor = wfxCG(wfxSurface());

    _logView = [[NSTextView alloc] initWithFrame:NSMakeRect(0, 0, w, 130)];
    _logView.editable = NO;
    _logView.selectable = YES;
    _logView.drawsBackground = YES;
    _logView.backgroundColor = wfxSurface();
    _logView.textColor = wfxGreen();
    _logView.font = wfxMono(11.0);
    _logView.textContainerInset = NSMakeSize(8, 8);
    _logView.autoresizingMask = NSViewWidthSizable;
    scroll.documentView = _logView;
    [root addSubview:scroll];

    // Current file progress (labels y = 130..146, bar y = 114..126)
    _fileLabel = wfxLabel(@"Ready", 11, wfxDimGreen(), NO, NSTextAlignmentLeft);
    _fileLabel.frame = NSMakeRect(pad, 130, w - 185, 16);
    [root addSubview:_fileLabel];

    _fileStatsLabel = wfxLabel(@"", 11, wfxGreen(), NO, NSTextAlignmentRight);
    _fileStatsLabel.font = wfxMonoDigits(11);
    _fileStatsLabel.frame = NSMakeRect(pad + w - 185, 130, 185, 16);
    [root addSubview:_fileStatsLabel];

    _fileBar = [[WFXProgressBar alloc] initWithFrame:NSMakeRect(pad, 114, w, 12)];
    [root addSubview:_fileBar];

    // Overall progress (labels y = 90..106, bar y = 74..86)
    _overallMetaLabel = wfxLabel(@"Overall", 11, wfxDimGreen(), NO, NSTextAlignmentLeft);
    _overallMetaLabel.font = wfxMonoDigits(11);
    _overallMetaLabel.frame = NSMakeRect(pad, 90, w - 132, 16);
    [root addSubview:_overallMetaLabel];

    _timerLabel = wfxLabel(@"00:00", 11, wfxDimGreen(), NO, NSTextAlignmentRight);
    _timerLabel.font = wfxMonoDigits(11);
    _timerLabel.frame = NSMakeRect(pad + w - 132, 90, 70, 16);
    [root addSubview:_timerLabel];

    _overallPctLabel = wfxLabel(@"0.0%", 11, wfxGreen(), NO, NSTextAlignmentRight);
    _overallPctLabel.font = wfxMonoDigits(11);
    _overallPctLabel.frame = NSMakeRect(pad + w - 58, 90, 58, 16);
    [root addSubview:_overallPctLabel];

    _overallBar = [[WFXProgressBar alloc] initWithFrame:NSMakeRect(pad, 74, w, 12)];
    [root addSubview:_overallBar];

    // Action buttons (y = 32..64)
    _inspectBtn = [[WFXButton alloc] initWithFrame:NSMakeRect(pad, 32, 112, 32) title:@"Inspect ISO" primary:NO];
    _inspectBtn.target = self;
    _inspectBtn.action = @selector(inspectAction:);
    [root addSubview:_inspectBtn];

    _ejectBtn = [[WFXButton alloc] initWithFrame:NSMakeRect(pad + 122, 32, 96, 32) title:@"Eject" primary:NO];
    _ejectBtn.target = self;
    _ejectBtn.action = @selector(ejectAction:);
    _ejectBtn.enabled = NO;
    [root addSubview:_ejectBtn];

    _startBtn = [[WFXButton alloc] initWithFrame:NSMakeRect(pad + w - 180, 32, 180, 32) title:@"Start" primary:YES];
    _startBtn.target = self;
    _startBtn.action = @selector(startOrStopAction:);
    [root addSubview:_startBtn];

    // Footer (y = 10..24)
    NSTextField *footer = wfxLabel(@"WinForgeX v0.1.2 · MIT License · 100% Offline", 10, wfxMutedGreen(), NO, NSTextAlignmentCenter);
    footer.frame = NSMakeRect(pad, 10, w, 14);
    [root addSubview:footer];

    [self appendLog:@"[ready] Select a Windows ISO and target USB drive."];
}

- (void)appendLog:(NSString *)line {
    static const NSUInteger kMaxLogLines = 600;
    NSString *prefix = @"";
    if (_elapsedTimer != nil && _startTime > 0.0) {
        prefix = [NSString stringWithFormat:@"[%@] ", wfxFormatDuration(CFAbsoluteTimeGetCurrent() - _startTime)];
    }
    NSString *entry = [NSString stringWithFormat:@"%@%@\n", prefix, line];
    NSAttributedString *attr = [[NSAttributedString alloc]
        initWithString:entry
            attributes:@{NSForegroundColorAttributeName: wfxGreen(), NSFontAttributeName: wfxMono(11.0)}];
    NSTextStorage *ts = _logView.textStorage;
    [ts appendAttributedString:attr];
    _logLineCount++;
    if (_logLineCount > kMaxLogLines) {
        NSString *full = ts.string;
        NSRange nl = [full rangeOfString:@"\n"];
        if (nl.location != NSNotFound) {
            [ts deleteCharactersInRange:NSMakeRange(0, nl.location + 1)];
            _logLineCount--;
        }
    }
    [_logView scrollRangeToVisible:NSMakeRange(ts.length, 0)];
}

- (void)beginSleepAssertionIfNeeded {
    if (_sleepActivity != nil) return;
    if (_keepAwakeCheck.state != NSControlStateValueOn) return;
    _sleepActivity = [NSProcessInfo.processInfo beginActivityWithOptions:NSActivityIdleSystemSleepDisabled
                                                                  reason:@"Writing Windows USB installer"];
    [self appendLog:@"[power] Sleep prevention active (display can still lock)."];
}

- (void)endSleepAssertionLog:(BOOL)shouldLog {
    if (_sleepActivity == nil) return;
    [NSProcessInfo.processInfo endActivity:_sleepActivity];
    _sleepActivity = nil;
    if (shouldLog) {
        [self appendLog:@"[power] Sleep prevention released."];
    }
}

- (void)chooseISO:(id)sender {
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.canChooseFiles = YES;
    panel.canChooseDirectories = YES;
    panel.allowsMultipleSelection = NO;
    if ([panel runModal] == NSModalResponseOK && panel.URL.path) {
        _isoField.stringValue = panel.URL.path;
        [self appendLog:[NSString stringWithFormat:@"[iso] %@", panel.URL.path]];
    }
}

- (void)refreshDisks:(id)sender {
    [_diskPopup removeAllItems];
    [_diskIDs removeAllObjects];

    NSString *engine = [self enginePath];
    if (!engine) {
        [self->_diskPopup addItemWithTitle:@"Engine binary missing"];
        [self appendLog:@"[error] Missing bundled winforgex-engine binary."];
        return;
    }
    dispatch_async(dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT, 0), ^{
        NSTask *task = [[NSTask alloc] init];
        task.executableURL = [NSURL fileURLWithPath:engine];
        task.arguments = @[@"--list-disks"];
        NSPipe *pipe = [NSPipe pipe];
        task.standardOutput = pipe;
        task.standardError = [NSPipe pipe];

        NSData *outData = nil;
        @try {
            [task launch];
            outData = [pipe.fileHandleForReading readDataToEndOfFile];
            [task waitUntilExit];
        } @catch (NSException *ex) {
            outData = nil;
        }

        NSString *text = outData ? [[NSString alloc] initWithData:outData encoding:NSUTF8StringEncoding] : @"";
        dispatch_async(dispatch_get_main_queue(), ^{
            NSArray<NSString *> *lines = [text componentsSeparatedByCharactersInSet:NSCharacterSet.newlineCharacterSet];
            for (NSString *line in lines) {
                if (line.length == 0) continue;
                NSArray<NSString *> *parts = [line componentsSeparatedByString:@"\t"];
                if (parts.count >= 3) {
                    [self->_diskIDs addObject:parts[0]];
                    [self->_diskPopup addItemWithTitle:parts[2]];
                }
            }
            if (self->_diskIDs.count == 0) {
                [self->_diskPopup addItemWithTitle:@"No external USB drives found"];
            }
            if (sender != nil) {
                [self appendLog:[NSString stringWithFormat:@"[disks] Found %lu external USB drive(s).",
                                 (unsigned long)self->_diskIDs.count]];
            }
            self->_ejectBtn.enabled = (!self->_running && self->_diskIDs.count > 0);
        });
    });
}

- (void)showAbout:(id)sender {
    NSAlert *alert = [[NSAlert alloc] init];
    alert.messageText = @"WinForgeX v0.1.2";
    alert.informativeText = @"Offline Windows USB installer creator for macOS.\n\nPure Rust core (std only, zero external crates) with a lightweight native AppKit front-end.\n\nMIT License.";
    [alert runModal];
}

- (void)setControlsDisabled:(BOOL)disabled {
    _isoField.enabled = !disabled;
    _chooseBtn.enabled = !disabled;
    _diskPopup.enabled = !disabled;
    _refreshBtn.enabled = !disabled;
    _fsControl.enabled = !disabled;
    _patchCheck.enabled = !disabled;
    _bypassMSACheck.enabled = !disabled;
    _telemetryCheck.enabled = !disabled;
    _skipOOBECheck.enabled = !disabled;
    _unlockEditionsCheck.enabled = !disabled;
    _ejectWhenDoneCheck.enabled = !disabled;
    _keepAwakeCheck.enabled = !disabled;
    _inspectBtn.enabled = !disabled;
    _ejectBtn.enabled = (!disabled && _diskIDs.count > 0);
}

- (void)setBusy:(BOOL)busy startTimer:(BOOL)startTimer {
    _running = busy;
    [self setControlsDisabled:busy];
    _startBtn.enabled = YES;
    _startBtn.title = busy ? @"Stop" : @"Start";
    _startBtn.primaryStyle = !busy;
    [_startBtn updateStyle];

    if (busy && startTimer) {
        _startTime = CFAbsoluteTimeGetCurrent();
        _timerLabel.stringValue = @"00:00";
        _elapsedTimer = [NSTimer scheduledTimerWithTimeInterval:1.0 target:self selector:@selector(tickTimer) userInfo:nil repeats:YES];
        [self beginSleepAssertionIfNeeded];
    } else if (!busy) {
        [self endSleepAssertionLog:YES];
        if (_elapsedTimer) {
            [_elapsedTimer invalidate];
            _elapsedTimer = nil;
        }
    }
}

- (void)tickTimer {
    _timerLabel.stringValue = wfxFormatDuration(CFAbsoluteTimeGetCurrent() - _startTime);
}

- (void)appendOptionFlagsTo:(NSMutableArray<NSString *> *)args {
    if (_patchCheck.state == NSControlStateValueOn) [args addObject:@"--patch-win11"];
    if (_bypassMSACheck.state == NSControlStateValueOn) [args addObject:@"--bypass-msa"];
    if (_telemetryCheck.state == NSControlStateValueOn) [args addObject:@"--disable-telemetry"];
    if (_skipOOBECheck.state == NSControlStateValueOn) [args addObject:@"--skip-oobe"];
    if (_unlockEditionsCheck.state == NSControlStateValueOn) [args addObject:@"--unlock-editions"];
}

- (void)inspectAction:(id)sender {
    if (_running) return;
    NSString *iso = [_isoField.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (iso.length == 0) {
        [self appendLog:@"[error] Choose a Windows ISO or folder first."];
        return;
    }
    NSMutableArray<NSString *> *args = [NSMutableArray arrayWithObjects:@"--iso", iso, @"--fs", (_fsControl.selectedSegment == 0 ? @"fat32" : @"exfat"), @"--dry-run", @"--events", nil];
    [self appendOptionFlagsTo:args];
    [self appendLog:@"[inspect] Scanning source..."];
    [self runEngineWithArgs:args mode:WFXModeDryRun ejectDiskID:nil ejectDiskTitle:nil forceEject:NO];
}

- (void)ejectAction:(id)sender {
    if (_running) return;
    NSInteger idx = _diskPopup.indexOfSelectedItem;
    if (idx < 0 || idx >= (NSInteger)_diskIDs.count) {
        [self appendLog:@"[error] Select a target USB drive first."];
        return;
    }
    NSString *diskID = _diskIDs[(NSUInteger)idx];
    NSString *diskTitle = _diskPopup.titleOfSelectedItem ?: diskID;
    [self startEjectDiskID:diskID title:diskTitle force:NO];
}

- (void)startEjectDiskID:(NSString *)diskID title:(NSString *)diskTitle force:(BOOL)force {
    _didEject = NO;
    _fileLabel.stringValue = [NSString stringWithFormat:@"%@ %@...", (force ? @"Force ejecting" : @"Ejecting"), diskID];
    [self appendLog:[NSString stringWithFormat:@"[eject] %@ %@...",
                     (force ? @"Force ejecting" : @"Starting safe eject for"), diskTitle]];
    NSMutableArray<NSString *> *args = [NSMutableArray arrayWithObjects:@"--eject-disk", diskID, @"--events", nil];
    if (force) [args addObject:@"--force-eject"];
    [self runEngineWithArgs:args mode:WFXModeEject ejectDiskID:diskID ejectDiskTitle:diskTitle forceEject:force];
}

- (void)startOrStopAction:(id)sender {
    if (_running) {
        [self stopActiveTask];
        [self appendLog:@"[stop] Cancelling..."];
        return;
    }
    NSString *iso = [_isoField.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (iso.length == 0) {
        [self appendLog:@"[error] Choose a Windows ISO or folder first."];
        return;
    }
    NSInteger idx = _diskPopup.indexOfSelectedItem;
    if (idx < 0 || idx >= (NSInteger)_diskIDs.count) {
        [self appendLog:@"[error] Select a target USB drive first."];
        return;
    }
    NSString *diskID = _diskIDs[(NSUInteger)idx];
    NSString *diskTitle = _diskPopup.titleOfSelectedItem ?: diskID;
    NSString *fs = (_fsControl.selectedSegment == 0 ? @"fat32" : @"exfat");

    NSAlert *confirm = [[NSAlert alloc] init];
    confirm.alertStyle = NSAlertStyleWarning;
    confirm.messageText = @"Erase Target USB Drive?";
    confirm.informativeText = [NSString stringWithFormat:@"ALL DATA on %@ will be erased and formatted as %@ (MBR).", diskTitle, fs.uppercaseString];
    [confirm addButtonWithTitle:@"Cancel"];
    [confirm addButtonWithTitle:@"Erase & Write"];
    if ([confirm runModal] != NSAlertSecondButtonReturn) return;

    NSMutableArray<NSString *> *args = [NSMutableArray arrayWithObjects:@"--iso", iso, @"--disk", diskID, @"--fs", fs, @"--yes", @"--events", nil];
    [self appendOptionFlagsTo:args];
    if (_ejectWhenDoneCheck.state == NSControlStateValueOn) [args addObject:@"--eject"];
    _didEject = NO;
    _fileBar.fraction = 0.0;
    _overallBar.fraction = 0.0;
    _fileStatsLabel.stringValue = @"";
    _overallPctLabel.stringValue = @"0.0%";
    _overallMetaLabel.stringValue = @"Overall";
    [self runEngineWithArgs:args mode:WFXModeWrite ejectDiskID:diskID ejectDiskTitle:diskTitle forceEject:NO];
}

- (void)stopActiveTask {
    if (_activeTask && _activeTask.isRunning) {
        kill(_activeTask.processIdentifier, SIGINT);
    }
}

- (void)runEngineWithArgs:(NSArray<NSString *> *)args
                     mode:(WFXMode)mode
              ejectDiskID:(NSString *)ejectDiskID
           ejectDiskTitle:(NSString *)ejectDiskTitle
               forceEject:(BOOL)forceEject {
    NSString *engine = [self enginePath];
    if (!engine) {
        [self appendLog:@"[error] Missing bundled winforgex-engine binary."];
        return;
    }
    [self setBusy:YES startTimer:(mode == WFXModeWrite)];
    dispatch_async(dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT, 0), ^{
        NSTask *task = [[NSTask alloc] init];
        task.executableURL = [NSURL fileURLWithPath:engine];
        task.arguments = args;
        NSPipe *outPipe = [NSPipe pipe];
        NSPipe *errPipe = [NSPipe pipe];
        task.standardOutput = outPipe;
        task.standardError = errPipe;

        self->_activeTask = task;
        __block NSData *errData = nil;
        dispatch_group_t grp = dispatch_group_create();
        dispatch_group_async(grp, dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT, 0), ^{
            errData = [errPipe.fileHandleForReading readDataToEndOfFile];
        });

        @try {
            [task launch];
        } @catch (NSException *ex) {
            dispatch_async(dispatch_get_main_queue(), ^{
                [self appendLog:[NSString stringWithFormat:@"[error] Failed to launch engine: %@", ex.reason]];
                [self setBusy:NO startTimer:NO];
            });
            return;
        }

        NSMutableData *pending = [NSMutableData data];
        NSFileHandle *fh = outPipe.fileHandleForReading;
        while (YES) {
            NSData *chunk = [fh availableData];
            if (chunk.length == 0) break;
            [pending appendData:chunk];
            while (YES) {
                NSRange nl = [pending rangeOfData:[@"\n" dataUsingEncoding:NSUTF8StringEncoding] options:0 range:NSMakeRange(0, pending.length)];
                if (nl.location == NSNotFound) break;
                NSData *lineData = [pending subdataWithRange:NSMakeRange(0, nl.location)];
                [pending replaceBytesInRange:NSMakeRange(0, nl.location + 1) withBytes:NULL length:0];
                NSString *line = [[NSString alloc] initWithData:lineData encoding:NSUTF8StringEncoding];
                if (line.length > 0) {
                    dispatch_async(dispatch_get_main_queue(), ^{
                        [self handleEventLine:line];
                    });
                }
            }
        }
        dispatch_group_wait(grp, DISPATCH_TIME_FOREVER);
        [task waitUntilExit];
        int status = task.terminationStatus;
        NSString *errText = errData ? [[NSString alloc] initWithData:errData encoding:NSUTF8StringEncoding] : @"";

        dispatch_async(dispatch_get_main_queue(), ^{
            self->_activeTask = nil;
            [self setBusy:NO startTimer:NO];
            if (status != 0) {
                NSString *trimmed = [errText stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
                if (trimmed.length > 0) {
                    [self appendLog:[NSString stringWithFormat:@"[fail] %@", trimmed]];
                } else {
                    [self appendLog:[NSString stringWithFormat:@"[fail] Exited with code %d", status]];
                }
                self->_fileLabel.stringValue = (mode == WFXModeEject) ? @"Eject failed" : @"Failed";
                if (mode == WFXModeEject && !forceEject && ejectDiskID.length > 0 &&
                    [trimmed rangeOfString:@"cancelled" options:NSCaseInsensitiveSearch].location == NSNotFound) {
                    NSAlert *alert = [[NSAlert alloc] init];
                    alert.alertStyle = NSAlertStyleWarning;
                    alert.messageText = [NSString stringWithFormat:@"Could not eject %@", ejectDiskID];
                    alert.informativeText = [NSString stringWithFormat:@"%@\n\nForce eject unmounts the volume immediately even if Finder or Spotlight is holding it open.",
                                             trimmed.length > 0 ? trimmed : @"The drive is busy."];
                    [alert addButtonWithTitle:@"Cancel"];
                    [alert addButtonWithTitle:@"Force Eject"];
                    if ([alert runModal] == NSAlertSecondButtonReturn) {
                        [self startEjectDiskID:ejectDiskID title:(ejectDiskTitle ?: ejectDiskID) force:YES];
                    }
                }
            } else if (mode == WFXModeDryRun) {
                self->_fileLabel.stringValue = @"Inspection complete";
            } else if (mode == WFXModeEject) {
                self->_fileLabel.stringValue = @"Ejected — safe to unplug";
            } else {
                if (!self->_didEject) {
                    self->_fileLabel.stringValue = @"Complete";
                }
                self->_fileBar.fraction = 1.0;
                self->_overallBar.fraction = 1.0;
                self->_overallPctLabel.stringValue = @"100.0%";
            }
        });
    });
}

- (void)handleEventLine:(NSString *)line {
    NSArray<NSString *> *p = [line componentsSeparatedByString:@"\t"];
    if (p.count == 0) return;
    NSString *tag = p[0];

    if ([tag isEqualToString:@"PHASE"] && p.count >= 2) {
        _fileLabel.stringValue = p[1];
        [self appendLog:[NSString stringWithFormat:@">> %@", p[1]]];
    } else if ([tag isEqualToString:@"LOG"] && p.count >= 2) {
        [self appendLog:[NSString stringWithFormat:@"[info] %@", p[1]]];
    } else if ([tag isEqualToString:@"PLAN"] && p.count >= 7) {
        unsigned long long bytes = strtoull(p[3].UTF8String, NULL, 10);
        [self appendLog:[NSString stringWithFormat:@"[plan] %@ files, %@ dirs (%@) · %@ · %@ · %@ edition(s)",
                         p[1], p[2], wfxFormatBytes(bytes), p[4], p[5], p[6]]];
    } else if ([tag isEqualToString:@"START"] && p.count >= 3) {
        unsigned long long sz = strtoull(p[2].UTF8String, NULL, 10);
        _fileLabel.stringValue = p[1];
        _fileStatsLabel.stringValue = [NSString stringWithFormat:@"0 B / %@  0.0%%", wfxFormatBytes(sz)];
        _fileBar.fraction = 0.0;
    } else if ([tag isEqualToString:@"PROG"] && p.count >= 8) {
        unsigned long long copied = strtoull(p[2].UTF8String, NULL, 10);
        unsigned long long ftotal = strtoull(p[3].UTF8String, NULL, 10);
        unsigned long long oc = strtoull(p[4].UTF8String, NULL, 10);
        unsigned long long ot = strtoull(p[5].UTF8String, NULL, 10);
        unsigned long long spd = strtoull(p[6].UTF8String, NULL, 10);
        double ff = ftotal > 0 ? MIN(1.0, (double)copied / (double)ftotal) : 1.0;
        double of = ot > 0 ? MIN(1.0, (double)oc / (double)ot) : 0.0;
        _fileLabel.stringValue = p[1];
        _fileStatsLabel.stringValue = [NSString stringWithFormat:@"%@ / %@  %.1f%%",
                                       wfxFormatBytes(MIN(copied, ftotal)), wfxFormatBytes(ftotal), ff * 100.0];
        _fileBar.fraction = ff;
        _overallBar.fraction = of;
        _overallPctLabel.stringValue = [NSString stringWithFormat:@"%.1f%%", of * 100.0];
        _overallMetaLabel.stringValue = spd > 0
            ? [NSString stringWithFormat:@"Overall  %@/s  ETA %@", wfxFormatBytes(spd), p[7]]
            : [NSString stringWithFormat:@"Overall  ETA %@", p[7]];
    } else if ([tag isEqualToString:@"DONE"] && p.count >= 5) {
        unsigned long long sz = strtoull(p[2].UTF8String, NULL, 10);
        unsigned long long oc = strtoull(p[3].UTF8String, NULL, 10);
        unsigned long long ot = strtoull(p[4].UTF8String, NULL, 10);
        double of = ot > 0 ? MIN(1.0, (double)oc / (double)ot) : 0.0;
        _fileBar.fraction = 1.0;
        _fileStatsLabel.stringValue = [NSString stringWithFormat:@"%@ / %@  100.0%%", wfxFormatBytes(sz), wfxFormatBytes(sz)];
        _overallBar.fraction = of;
        _overallPctLabel.stringValue = [NSString stringWithFormat:@"%.1f%%", of * 100.0];
    } else if ([tag isEqualToString:@"SUCCESS"] && p.count >= 7) {
        unsigned long long bw = strtoull(p[2].UTF8String, NULL, 10);
        [self appendLog:[NSString stringWithFormat:@"[done] %@ written to %@ in %@ (%@ files, %@ SWM, %@ patched)",
                         wfxFormatBytes(bw), p[3], p[1], p[4], p[5], p[6]]];
        _timerLabel.stringValue = p[1];
    } else if ([tag isEqualToString:@"EJECTED"] && p.count >= 2) {
        _didEject = YES;
        [self appendLog:[NSString stringWithFormat:@"[eject] Ejected %@. Safe to unplug.", p[1]]];
        _fileLabel.stringValue = @"Ejected — safe to unplug";
        [self refreshDisks:nil];
    } else if ([tag isEqualToString:@"DRYRUN_OK"]) {
        [self appendLog:@"[ok] Dry run complete. No disk modified."];
    }
}

@end

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        app.activationPolicy = NSApplicationActivationPolicyRegular;
        AppController *controller = [[AppController alloc] init];
        app.delegate = controller;
        [app run];
    }
    return 0;
}

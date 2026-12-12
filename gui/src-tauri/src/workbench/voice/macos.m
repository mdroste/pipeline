// One utterance at a time. The main queue owns the operation, permission
// callbacks, timers and audio teardown. Only the tap touches input buffers.
// Never use network recognition or promote an interim result to a message.
#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <Speech/Speech.h>

typedef void (*VoiceNotify)(uint32_t, const char *, const char *);

@interface PipelineVoice : NSObject <AVSpeechSynthesizerDelegate>
@property(nonatomic) uint32_t identifier;
@property(nonatomic) VoiceNotify notify;
@property(nonatomic, strong) AVAudioEngine *engine;
@property(nonatomic, strong) SFSpeechRecognizer *recognizer;
@property(nonatomic, strong) SFSpeechAudioBufferRecognitionRequest *request;
@property(nonatomic, strong) SFSpeechRecognitionTask *task;
@property(nonatomic, strong) AVSpeechSynthesizer *speaker;
@property(nonatomic, strong) NSTimer *deadline;
@property(nonatomic, strong) NSTimer *silence;
@property(nonatomic) BOOL tapped;
@end

static PipelineVoice *current;

@implementation PipelineVoice

- (void)stopInput {
    [_silence invalidate];
    _silence = nil;
    if (_tapped) {
        _tapped = NO;
        [_engine stop];
        [_engine.inputNode removeTapOnBus:0];
        [_request endAudio];
    }
}

- (void)finish:(const char *)kind text:(NSString *)text {
    if (current != self) return;
    [[NSNotificationCenter defaultCenter] removeObserver:self];
    [_deadline invalidate];
    [self stopInput];
    [_task cancel];
    _speaker.delegate = nil;
    [_speaker stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
    self.notify(_identifier, kind, text.UTF8String ?: "");
    current = nil;
}

- (void)fail:(NSString *)reason {
    [self finish:"error" text:reason];
}

- (void)cancel:(NSNotification *)notification {
    [self finish:"cancelled" text:@""];
}

// A webview crash or a missing callback must not leave the microphone open.
- (void)limit:(NSTimeInterval)seconds reason:(NSString *)reason {
    [_deadline invalidate];
    __weak PipelineVoice *owner = self;
    self.deadline = [NSTimer scheduledTimerWithTimeInterval:seconds repeats:NO block:^(__unused NSTimer *timer) {
        [owner fail:reason];
    }];
}

- (void)observeFocus {
    [[NSNotificationCenter defaultCenter] addObserver:self selector:@selector(cancel:)
        name:NSApplicationDidResignActiveNotification object:NSApp];
    [[NSNotificationCenter defaultCenter] addObserver:self selector:@selector(cancel:)
        name:NSWindowDidResignKeyNotification object:NSApp.keyWindow];
}

- (void)receive:(SFSpeechRecognitionResult *)result error:(NSError *)error {
    if (current != self) return;
    if (error) {
        [self fail:@"Speech recognition stopped. Check your microphone and try again."];
        return;
    }
    NSString *text = result.bestTranscription.formattedString;
    if (result.isFinal) {
        if (!text.length) [self fail:@"No speech detected. Try again."];
        else if (NSApp.active && NSApp.keyWindow) [self finish:"final" text:text];
        else [self cancel:nil];
    } else if (_tapped && text.length) {
        self.notify(_identifier, "partial", text.UTF8String ?: "");
        // End the audio after a pause and let the recognizer finalize it.
        [_silence invalidate];
        __weak PipelineVoice *owner = self;
        self.silence = [NSTimer scheduledTimerWithTimeInterval:1.8 repeats:NO block:^(__unused NSTimer *timer) {
            [owner stopInput];
            [owner limit:6 reason:@"Speech recognition took too long. Try again."];
        }];
    }
}

- (void)listen {
    if (current != self) return;
    if (!NSApp.active || !NSApp.keyWindow) {
        [self fail:@"Return to the conversation and start voice chat again."];
        return;
    }
    [self observeFocus];
    self.recognizer = [[SFSpeechRecognizer alloc] init];
    if (!_recognizer.supportsOnDeviceRecognition) {
        [self fail:@"On-device speech recognition is unavailable for this Mac’s language. Check Dictation in Keyboard settings."];
        return;
    }
    if (!_recognizer.available) {
        [self fail:@"Speech recognition is unavailable. Try again later."];
        return;
    }
    self.request = [[SFSpeechAudioBufferRecognitionRequest alloc] init];
    _request.requiresOnDeviceRecognition = YES;
    _request.shouldReportPartialResults = YES;
    _request.addsPunctuation = YES;
    self.engine = [[AVAudioEngine alloc] init];
    AVAudioInputNode *input = _engine.inputNode;
    AVAudioFormat *format = [input outputFormatForBus:0];
    if (!format.channelCount || format.sampleRate <= 0) {
        [self fail:@"No microphone available. Choose an input in Sound settings."];
        return;
    }

    __weak PipelineVoice *owner = self;
    self.task = [_recognizer recognitionTaskWithRequest:_request
        resultHandler:^(SFSpeechRecognitionResult *result, NSError *error) {
            dispatch_async(dispatch_get_main_queue(), ^{ [owner receive:result error:error]; });
        }];
    SFSpeechAudioBufferRecognitionRequest *request = _request;
    // The input device can disappear between the format check and tap setup.
    @try {
        AVAudioNodeTapBlock tap = ^(AVAudioPCMBuffer *buffer, __unused AVAudioTime *time) {
            [request appendAudioPCMBuffer:buffer];
        };
        AVAudioFrameCount frames = (AVAudioFrameCount)(format.sampleRate * 0.1);
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 270000
        if (@available(macOS 27, *)) {
            if (![input installTapOnBus:0 bufferSize:frames format:format error:NULL block:tap]) {
                [self fail:@"Cannot use this microphone. Check Sound settings and try again."];
                return;
            }
        } else
#endif
        {
            [input installTapOnBus:0 bufferSize:frames format:format block:tap];
        }
        _tapped = YES;
        [_engine prepare];
        if (![_engine startAndReturnError:NULL]) {
            [self fail:@"Could not start the microphone. Check Sound settings and try again."];
            return;
        }
    } @catch (NSException *exception) {
        [self fail:@"The microphone is unavailable. Check Sound settings and try again."];
        return;
    }
    [self limit:55 reason:@"Listening timed out. Try a shorter question."];
    self.notify(_identifier, "listening", "");
}

- (void)requestMicrophone {
    if (current != self) return;
    __weak PipelineVoice *owner = self;
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL granted) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (granted) [owner listen];
            else [owner fail:@"Allow microphone access in System Settings → Privacy & Security → Microphone."];
        });
    }];
}

- (void)authorize {
    [self limit:90 reason:@"Start voice chat again after granting access."];
    __weak PipelineVoice *owner = self;
    [SFSpeechRecognizer requestAuthorization:^(SFSpeechRecognizerAuthorizationStatus status) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (status == SFSpeechRecognizerAuthorizationStatusAuthorized) [owner requestMicrophone];
            else [owner fail:@"Allow speech recognition in System Settings → Privacy & Security → Speech Recognition."];
        });
    }];
}

- (void)speak:(NSString *)text {
    [self observeFocus];
    [self limit:900 reason:@"Playback stopped. The full reply is in the conversation."];
    self.speaker = [[AVSpeechSynthesizer alloc] init];
    _speaker.delegate = self;
    [_speaker speakUtterance:[AVSpeechUtterance speechUtteranceWithString:text]];
}

- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didFinishSpeechUtterance:(AVSpeechUtterance *)utterance {
    dispatch_async(dispatch_get_main_queue(), ^{ [self finish:"spoken" text:@""]; });
}

- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didCancelSpeechUtterance:(AVSpeechUtterance *)utterance {
    dispatch_async(dispatch_get_main_queue(), ^{ [self cancel:nil]; });
}

@end

void pipeline_voice_start(uint32_t identifier, const char *text, VoiceNotify notify) {
    NSString *reply = text ? [NSString stringWithUTF8String:text] : nil;
    dispatch_async(dispatch_get_main_queue(), ^{
        [current cancel:nil];
        current = [[PipelineVoice alloc] init];
        current.identifier = identifier;
        current.notify = notify;
        if (!NSApp.active || !NSApp.keyWindow) [current cancel:nil];
        else if (reply) [current speak:reply];
        else [current authorize];
    });
}

void pipeline_voice_stop(uint32_t identifier) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (current.identifier == identifier) [current cancel:nil];
    });
}
